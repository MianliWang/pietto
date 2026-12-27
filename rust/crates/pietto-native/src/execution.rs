//! The execution half of the shell (lead ruling R-W9-30): `execute` over pietto-execution, its
//! `ResultHandle` and `ResultBatch` as frozen pyclasses, the caller's Arrow tables in and the
//! result batches out through the Arrow C data interface, and `UnclosedHandleWarning` from a
//! `weakref.finalize` as Python arms it. Refusals are raised as the Python package's own classes
//! (`pietto.execution._errors`), outcomes built as its `Outcome`.
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::mpsc::{RecvTimeoutError, SendError, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use pyo3::IntoPyObjectExt;
use pyo3::exceptions::{PyMemoryError, PyRuntimeError, PyTypeError};
use pyo3::prelude::*;
use pyo3::types::{PyBool, PyBytes, PyCapsule, PyDict, PyFloat, PyInt, PyString, PyTuple};

use pietto_cli_core::cli::on_command_stack;
use pietto_exec::_project::project_check_execution::Value as Sql;
use pietto_exec::_project::project_execution::{
    ExecutionError as ProjectExecutionError, Origin, Pin, RowSecurity,
};
use pietto_exec::_project::project_execution_postgres_adbc_native::DRIVERS;
use pietto_exec::_project::project_premise_verification::PremiseSubject;
use pietto_execution::execution::_access::{
    ArrowTable, CallerTable, DuckDBArrowInput, DuckDBArrowResources, ExecutionLimits, MySQLAccess,
    MySQLDeploymentPremise, PostgresAccess, PostgresDeploymentPremise, SQLiteFileInput,
};
use pietto_execution::execution::_check as checks;
use pietto_execution::execution::_errors::{ExecutionError, Failure, Raised};
use pietto_execution::execution::_handle as core;
use pietto_execution::py::{Instance, Scalar, Value};
use pietto_plan::_project::project_sql_plan::Raised as PlanRaised;
use pietto_project_core::ports::{Date, Datetime, DecimalValue, PyValue};

use crate::arrow_ffi;

/// A loaded module, or None (an object of a type it defines cannot exist before it loads).
fn loaded<'py>(py: Python<'py>, name: &str) -> PyResult<Option<Bound<'py, PyAny>>> {
    let module = py
        .import("sys")?
        .getattr("modules")?
        .call_method1("get", (name,))?;
    Ok((!module.is_none()).then_some(module))
}

/// `type(obj) is module.name` for a loaded module.
fn exact(obj: &Bound<'_, PyAny>, module: Option<&Bound<'_, PyAny>>, name: &str) -> PyResult<bool> {
    match module {
        Some(module) => Ok(obj.get_type().is(&module.getattr(name)?)),
        None => Ok(false),
    }
}

fn type_name(obj: &Bound<'_, PyAny>) -> PyResult<String> {
    Ok(obj.get_type().name()?.to_string())
}

/// Any other object: only its type name (no execute() check reads a `repr()`).
fn other(obj: &Bound<'_, PyAny>) -> PyResult<Value> {
    Ok(Value::Other {
        type_name: type_name(obj)?,
        repr: String::new(),
    })
}

/// An exact `int` (never `bool`).
///
/// shortcut: an int past the 4300-digit `str()` limit arrives as an `Other` named `int`; no slot,
/// parameter or limit takes such a value. Upgrade if a refusal ever tells the two apart.
fn int(obj: &Bound<'_, PyAny>) -> PyResult<Value> {
    if let Ok(small) = obj.extract::<i64>() {
        return Ok(Value::Int(pyvalue::PyInt::from(small)));
    }
    let Ok(text) = obj.str() else {
        return other(obj);
    };
    let text = text.to_string();
    let negative = text.starts_with('-');
    pyvalue::PyInt::from_decimal(negative, text.trim_start_matches('-'))
        .map_or_else(|| other(obj), |n| Ok(Value::Int(n)))
}

/// `str(decimal)` as the `PyValue` of a `decimal.Decimal`.
fn decimal(text: &str) -> Option<DecimalValue> {
    let negative = text.starts_with('-');
    let rest = text.trim_start_matches('-');
    Some(match rest {
        "Infinity" => DecimalValue::Infinite { negative },
        _ if rest.contains("NaN") => DecimalValue::NaN {
            negative,
            signaling: rest.starts_with('s'),
            payload: rest.trim_start_matches('s').get(3..)?.to_owned(),
        },
        _ => DecimalValue::Finite(pyvalue::decimal::PyDecimal::from_literal(text)?),
    })
}

fn date_of(obj: &Bound<'_, PyAny>) -> PyResult<Option<Date>> {
    Ok(Date::new(
        obj.getattr("year")?.extract()?,
        obj.getattr("month")?.extract()?,
        obj.getattr("day")?.extract()?,
    ))
}

/// An exact `decimal.Decimal`, `datetime.date`, `datetime.datetime` or `uuid.UUID` as the binding
/// reads it, or None for any other object.
///
/// shortcut: a datetime whose `utcoffset()` raises, or whose `repr()` raises, is an `Other`; the
/// binding never sees such a value. Upgrade if a test hands one over.
fn scalar(py: Python<'_>, obj: &Bound<'_, PyAny>) -> PyResult<Option<Value>> {
    let module = |name| loaded(py, name);
    let value = if exact(obj, module("decimal")?.as_ref(), "Decimal")? {
        decimal(&obj.str()?.to_string()).map(PyValue::Decimal)
    } else if exact(obj, module("datetime")?.as_ref(), "date")? {
        date_of(obj)?.map(PyValue::Date)
    } else if exact(obj, module("datetime")?.as_ref(), "datetime")? {
        let Ok(offset) = obj.call_method0("utcoffset") else {
            return other(obj).map(Some);
        };
        let utcoffset = if offset.is_none() {
            None
        } else {
            // timedelta(seconds=1); the module is loaded, as the datetime's type is its own.
            let second = (obj.get_type().getattr("__module__"))
                .and_then(|name| py.import(name.cast::<PyString>()?.to_str()?))?
                .getattr("timedelta")?
                .call1((0, 1))?;
            Some(offset.call_method1("__floordiv__", (second,))?.extract()?)
        };
        date_of(obj)?
            .map(|date| -> PyResult<PyValue> {
                Ok(PyValue::Datetime(Datetime {
                    date,
                    hour: obj.getattr("hour")?.extract()?,
                    minute: obj.getattr("minute")?.extract()?,
                    second: obj.getattr("second")?.extract()?,
                    microsecond: obj.getattr("microsecond")?.extract()?,
                    utcoffset,
                }))
            })
            .transpose()?
    } else if exact(obj, module("uuid")?.as_ref(), "UUID")? {
        Some(PyValue::Uuid(obj.getattr("int")?.extract()?))
    } else {
        return Ok(None);
    };
    let (Some(value), Ok(repr)) = (value, obj.repr()) else {
        return other(obj).map(Some);
    };
    Ok(Some(Value::Scalar(Scalar {
        value,
        type_name: type_name(obj)?,
        repr: repr.to_string(),
    })))
}

/// A caller value as pietto-execution reads it. `depth` bounds the containers it walks: execute()
/// checks a container's items only by exact type, so a container nested deeper arrives as its
/// type name.
pub(crate) fn value(py: Python<'_>, obj: &Bound<'_, PyAny>, depth: u8) -> PyResult<Value> {
    if obj.is_none() {
        return Ok(Value::None);
    }
    if obj.is_exact_instance_of::<PyBool>() {
        return Ok(Value::Bool(obj.extract()?));
    }
    if obj.is_exact_instance_of::<PyInt>() {
        return int(obj);
    }
    if obj.is_exact_instance_of::<PyFloat>() {
        return Ok(Value::Float(obj.extract()?));
    }
    if obj.is_exact_instance_of::<PyString>() {
        return Ok(Value::Str(crate::_native::py_str(obj.cast()?)?));
    }
    if obj.is_exact_instance_of::<PyBytes>() {
        return Ok(Value::Bytes(obj.extract()?));
    }
    if depth < 2 && obj.is_exact_instance_of::<PyTuple>() {
        let items = obj.cast::<PyTuple>()?;
        return Ok(Value::Tuple(
            items
                .iter()
                .map(|item| value(py, &item, depth + 1))
                .collect::<PyResult<_>>()?,
        ));
    }
    if depth < 2 && obj.is_exact_instance_of::<PyDict>() {
        let pairs = obj.cast::<PyDict>()?;
        return Ok(Value::Dict(
            pairs
                .iter()
                .map(|(k, v)| Ok((value(py, &k, depth + 1)?, value(py, &v, depth + 1)?)))
                .collect::<PyResult<_>>()?,
        ));
    }
    if let Some(found) = scalar(py, obj)? {
        return Ok(found);
    }
    if let Some(found) = instance(py, obj, depth)? {
        return Ok(Value::Object(found));
    }
    if exact(obj, loaded(py, "pyarrow.lib")?.as_ref(), "Table")? {
        return Ok(Value::Table(ArrowTable(Arc::new(PyTable(
            obj.clone().unbind(),
        )))));
    }
    other(obj)
}

/// A `SQLiteFileInput`'s path as `_sqlite._path` reads it: an exact `str`, else `os.fspath(value)`
/// (a `str` result is the path; another result, or an `os.fspath` that raises, is no path,
/// PIE-R1002 EXECUTION_ACCESS as in Python).
///
/// shortcut: `os.fspath` runs here, before execute()'s other checks, where Python runs it after
/// the binding checks; only a `__fspath__` with side effects tells the two apart.
fn path(py: Python<'_>, obj: &Bound<'_, PyAny>) -> PyResult<Value> {
    if obj.is_exact_instance_of::<PyString>() {
        return value(py, obj, 2);
    }
    let fspath = match py.import("os")?.call_method1("fspath", (obj,)) {
        Ok(path) if path.is_exact_instance_of::<PyString>() => value(py, &path, 2)?,
        _ => return other(obj),
    };
    Ok(Value::PathLike {
        type_name: type_name(obj)?,
        repr: String::new(),
        fspath: Box::new(fspath),
    })
}

/// An instance of exactly one of pietto.execution's public input classes, or a CompiledQuery
/// whose template this extension compiled or loaded.
fn instance(py: Python<'_>, obj: &Bound<'_, PyAny>, depth: u8) -> PyResult<Option<Instance>> {
    let field = |name: &str| -> PyResult<Value> { value(py, &obj.getattr(name)?, depth + 1) };
    if exact(
        obj,
        loaded(py, "pietto.execution._query")?.as_ref(),
        "CompiledQuery",
    )? {
        let template = obj.getattr("_template")?;
        return Ok(template
            .cast::<crate::_native::CompiledTemplate>()
            .ok()
            .map(|t| Instance::CompiledQuery(t.get().0.clone())));
    }
    #[cfg(unix)]
    if exact(
        obj,
        loaded(py, "pietto.execution._workspace")?.as_ref(),
        "WorkspaceRef",
    )? {
        // shortcut: a WorkspaceRef the caller built with a non-`str` field (or a lone surrogate)
        // raises here, where Python's store refuses it; upgrade if a refusal ever reads one.
        let text = |name: &str| -> PyResult<String> { obj.getattr(name)?.extract() };
        return Ok(Some(Instance::WorkspaceRef(Arc::new(
            pietto_execution::execution::_workspace::WorkspaceRef {
                root: text("root")?,
                identity: text("identity")?,
            },
        ))));
    }
    let access = loaded(py, "pietto.execution._access")?;
    let access = access.as_ref();
    if exact(obj, access, "R2SourceInput")? {
        return r2_source_input(py, obj);
    }
    Ok(Some(if exact(obj, access, "PostgresAccess")? {
        Instance::PostgresAccess(Arc::new(PostgresAccess {
            host: field("host")?,
            port: field("port")?,
            database: field("database")?,
            user: field("user")?,
            password: field("password")?,
            sslmode: field("sslmode")?,
            ca_file: field("ca_file")?,
        }))
    } else if exact(obj, access, "MySQLAccess")? {
        Instance::MySQLAccess(Arc::new(MySQLAccess {
            host: field("host")?,
            port: field("port")?,
            database: field("database")?,
            user: field("user")?,
            password: field("password")?,
            ca_file: field("ca_file")?,
            account: field("account")?,
            roles: field("roles")?,
        }))
    } else if exact(obj, access, "PostgresDeploymentPremise")? {
        Instance::PostgresDeploymentPremise(Arc::new(PostgresDeploymentPremise {
            schemas: field("schemas")?,
            verify: field("verify")?,
        }))
    } else if exact(obj, access, "MySQLDeploymentPremise")? {
        Instance::MySQLDeploymentPremise(Arc::new(MySQLDeploymentPremise {
            schemas: field("schemas")?,
            verify: field("verify")?,
        }))
    } else if exact(obj, access, "DuckDBArrowInput")? {
        Instance::DuckDBArrowInput(Arc::new(DuckDBArrowInput {
            name: field("name")?,
            table: field("table")?,
        }))
    } else if exact(obj, access, "SQLiteFileInput")? {
        Instance::SQLiteFileInput(Arc::new(SQLiteFileInput {
            path: path(py, &obj.getattr("path")?)?,
        }))
    } else if exact(obj, access, "DuckDBArrowResources")? {
        Instance::DuckDBArrowResources(Arc::new(DuckDBArrowResources {
            input_bytes: field("input_bytes")?,
            memory_bytes: field("memory_bytes")?,
            threads: field("threads")?,
        }))
    } else if exact(obj, access, "ExecutionLimits")? {
        Instance::ExecutionLimits(Arc::new(ExecutionLimits {
            batch_rows: field("batch_rows")?,
            batch_bytes: field("batch_bytes")?,
            max_rows: field("max_rows")?,
            max_bytes: field("max_bytes")?,
            seconds: field("seconds")?,
            second_run: field("second_run")?,
        }))
    } else {
        return Ok(None);
    }))
}

/// An exact `R2SourceInput` as pietto-exec's (`str` fields only), each other field answered as
/// `retained_requirements` answers it: a `namespace` or `name` that is no `str` never matches its
/// source (None: an `Other`, PUBLIC_R2_SOURCE_ORDER at that item) and a `str` subclass matches by
/// value; any other field that is no exact `str` is `""`, which fails the same check
/// (SOURCE_IDENTIFIER, SOURCE_DECLARATION); `token_columns` keeps Python's own SOURCE_TOKENS
/// test (length and `set`), then fails `identifier` on each item that is no exact `str`.
///
/// shortcut: a lone surrogate counts as no `str`, and an unhashable token column as
/// SOURCE_TOKENS, where Python raises in `identifier`'s encode or in `set()`; upgrade if a test
/// hands one over.
fn r2_source_input(py: Python<'_>, obj: &Bound<'_, PyAny>) -> PyResult<Option<Instance>> {
    let data = |field: &Bound<'_, PyAny>| {
        let text = field.cast::<PyString>().ok()?;
        text.to_str().ok().map(str::to_owned)
    };
    let exact_data = |field: &Bound<'_, PyAny>| {
        (field.is_exact_instance_of::<PyString>())
            .then(|| data(field))
            .flatten()
    };
    let text = |name: &str| -> PyResult<String> {
        Ok(exact_data(&obj.getattr(name)?).unwrap_or_default())
    };
    let (Some(namespace), Some(name)) = (
        data(&obj.getattr("namespace")?),
        data(&obj.getattr("name")?),
    ) else {
        return Ok(None);
    };
    let columns = obj.getattr("token_columns")?;
    let mut token_columns = Vec::new();
    if let Ok(items) = columns.cast_exact::<PyTuple>() {
        let texts: Vec<Option<String>> = items.iter().map(|item| exact_data(&item)).collect();
        let distinct = || -> PyResult<bool> {
            let set = py.import("builtins")?.getattr("set")?.call1((items,))?;
            Ok(items.len() <= 16 && set.len()? == items.len())
        };
        if texts.iter().all(Option::is_some) {
            token_columns = texts.into_iter().flatten().collect();
        } else if distinct().unwrap_or(false) {
            let mut used: std::collections::HashSet<String> =
                texts.iter().flatten().cloned().collect();
            for found in texts {
                token_columns.push(found.unwrap_or_else(|| {
                    // A name `identifier` refuses (NUL), distinct from every other column.
                    let mut refused = String::from('\0');
                    while used.contains(&refused) {
                        refused.push('\0');
                    }
                    used.insert(refused.clone());
                    refused
                }));
            }
        }
    }
    Ok(Some(Instance::R2SourceInput(Arc::new(
        pietto_exec::_project::project_public_r2_proposal::R2SourceInput {
            namespace,
            name,
            provider: text("provider")?,
            version: text("version")?,
            revision: text("revision")?,
            registry_namespace: text("registry_namespace")?,
            registry_name: text("registry_name")?,
            definition: text("definition")?,
            token_columns,
            role: text("role")?,
            provider_guarantee: text("provider_guarantee")?,
        },
    ))))
}

/// A caller's `pyarrow.Table` (exact type), read in the caller's interpreter; its chunks cross
/// through the Arrow C data interface.
struct PyTable(Py<PyAny>);

impl PyTable {
    fn column<'py>(&self, py: Python<'py>, index: usize) -> PyResult<Bound<'py, PyAny>> {
        self.0.bind(py).call_method1("column", (index,))
    }
}

/// What an interpreter call on the caller's table raised, where the trait has no error: the
/// tables are exact `pyarrow.Table`s of the pinned PyArrow (check 12 ran), so these reads do not
/// fail on a table execute() admits.
fn expect<T>(result: PyResult<T>, what: &str) -> T {
    result.unwrap_or_else(|error| panic!("pyarrow.Table {what}: {error}"))
}

impl CallerTable for PyTable {
    fn repr(&self) -> String {
        Python::attach(|py| expect(self.0.bind(py).repr(), "repr").to_string())
    }

    fn num_rows(&self) -> i64 {
        Python::attach(|py| {
            let rows = self.0.bind(py).getattr("num_rows");
            expect(rows.and_then(|rows| rows.extract()), "num_rows")
        })
    }

    fn fields(&self) -> Vec<(Option<String>, Option<arrow_schema::DataType>)> {
        Python::attach(|py| {
            let schema = expect(self.0.bind(py).getattr("schema"), "schema");
            let fields = expect(schema.try_iter(), "schema fields");
            fields
                .map(|field| {
                    let field = expect(field, "field");
                    // A name that is not UTF-8 (`field.name` raises) is None: it matches no column.
                    let name = field.getattr("name").and_then(|name| name.extract()).ok();
                    (name, arrow_ffi::field_type(&field))
                })
                .collect()
        })
    }

    fn type_name(&self, index: usize) -> String {
        Python::attach(|py| {
            let schema = self.0.bind(py).getattr("schema");
            let field = schema.and_then(|schema| schema.call_method1("field", (index,)));
            // An extension type's `str()` is the caller's code.
            let name = field.and_then(|field| Ok(field.getattr("type")?.str()?.to_string()));
            name.map_or_else(
                |_| "another type".to_owned(),
                |name| name.chars().take(200).collect(),
            )
        })
    }

    fn nbytes(&self, index: usize) -> i64 {
        Python::attach(|py| {
            expect(
                self.column(py, index)
                    .and_then(|column| column.getattr("nbytes")?.extract()),
                "nbytes",
            )
        })
    }

    fn chunks(&self, index: usize) -> Vec<arrow_array::ArrayRef> {
        Python::attach(|py| {
            let chunks = expect(
                self.column(py, index)
                    .and_then(|column| column.getattr("chunks")),
                "chunks",
            );
            expect(chunks.try_iter(), "chunks")
                .map(|chunk| expect(arrow_ffi::import_array(&expect(chunk, "chunk")), "chunk"))
                .collect()
        })
    }
}

/// Check 12 runs the Python package's own `_extras.pyarrow()` in this interpreter (its
/// distribution and module-owner checks); its refusal maps back to the refusing word.
pub(crate) fn pyarrow() -> Option<String> {
    Python::attach(|py| {
        let checked = py
            .import("pietto._extras")
            .and_then(|extras| extras.call_method0("pyarrow"))
            .and_then(|pair| pair.get_item(1));
        match checked {
            Ok(refused) if refused.is_none() => None,
            Ok(refused) => {
                let detail: Option<String> = refused.get_item(1).and_then(|d| d.extract()).ok();
                let word = match detail.as_deref() {
                    Some("ARROW_DEPENDENCY_MISSING") => "EXECUTION_DEPENDENCY_MISSING",
                    _ => "ARROW_DEPENDENCY_VERSION",
                };
                Some(word.to_owned())
            }
            Err(_) => Some(String::new()),
        }
    })
}

/// The shell's answer to `pinned_modules` (lead ruling R-W9-36), installed at module init: the
/// Python package's own `pinned_modules` in this interpreter, so the distributions, the version
/// comparison, the module-origin check and the refusals (and their order) are Python's. Any
/// exception comes back as its class name and `str()`: `ExecutionError` with its code, or the
/// import failure Python propagates unchanged.
pub(crate) fn pinned_modules(
    pins: &[Pin<'_>],
    version_error: &str,
    required_origins: &[Origin<'_>],
) -> Result<(), PlanRaised> {
    Python::attach(|py| {
        let called = (|| -> PyResult<()> {
            let kwargs = PyDict::new(py);
            kwargs.set_item("required_origins", PyTuple::new(py, required_origins)?)?;
            py.import("pietto._extras")?
                .getattr("pinned_modules")?
                .call((PyTuple::new(py, pins)?, version_error), Some(&kwargs))?;
            Ok(())
        })();
        called.map_err(|error| {
            let value = error.value(py);
            let class = value.get_type().name().map(|n| n.to_string());
            PlanRaised::new(
                core::interned(&class.unwrap_or_default()),
                &value.str().map(|s| s.to_string()).unwrap_or_default(),
            )
        })
    })
}

/// The shell's answer to the ADBC route's `drivers()` (lead ruling R-W9-40), installed at module
/// init: the Python package's own `adbc_drivers()` in this interpreter (the pin check, then the
/// driver's library next to the found `adbc_driver_postgresql` package, with Python's checks and
/// refusals), whose last item is the library's path. Any exception comes back as for
/// [`pinned_modules`]. Then the library's bytes must be the ones the pinned distribution's RECORD
/// lists (lead ruling R-W9-42), or the route refuses as the pin check refuses another installed
/// version.
pub(crate) fn adbc_driver_library() -> Result<std::path::PathBuf, PlanRaised> {
    let library = Python::attach(|py| {
        let called = (|| -> PyResult<std::path::PathBuf> {
            let found = py
                .import("pietto._extras")?
                .getattr("adbc_drivers")?
                .call0()?;
            // The last item: the tuple lost the manager's two modules (lane l5depsdrop).
            found
                .get_item(-1)?
                .str()?
                .extract::<String>()
                .map(Into::into)
        })();
        called.map_err(|error| {
            let value = error.value(py);
            let class = value.get_type().name().map(|n| n.to_string());
            PlanRaised::new(
                core::interned(&class.unwrap_or_default()),
                &value.str().map(|s| s.to_string()).unwrap_or_default(),
            )
        })
    })?;
    let (distribution, version, _) = DRIVERS[0];
    // Checked before every load; the loader opens the file again by path afterwards.
    if pietto_execution::execution::_identity::recorded_library(&library, distribution, version) {
        Ok(library)
    } else {
        Err(ProjectExecutionError::new("POSTGRES_ADBC_DRIVER_PROFILE").into())
    }
}

/// A Python exception as pietto-execution's `Raised`.
pub(crate) fn raised(py: Python<'_>, error: &PyErr) -> Raised {
    let value = error.value(py);
    let class = value.get_type();
    let attr = |name: &str| value.getattr(name).ok();
    let args = attr("args").and_then(|args| {
        let args = args.cast::<PyTuple>().ok()?;
        Some(
            args.iter()
                .map(|item| {
                    item.is_exact_instance_of::<PyString>()
                        .then(|| item.to_string())
                })
                .collect(),
        )
    });
    Raised {
        module: class.module().map(|m| m.to_string()).unwrap_or_default(),
        name: class.name().map(|n| n.to_string()).unwrap_or_default(),
        args,
        sqlstate: attr("sqlstate")
            .filter(|s| s.is_exact_instance_of::<PyString>())
            .map(|s| s.to_string()),
        sqlite_errorcode: attr("sqlite_errorcode")
            .filter(|c| c.is_exact_instance_of::<PyInt>())
            .and_then(|c| c.extract().ok()),
        text: value.str().map(|s| s.to_string()).unwrap_or_default(),
        import_error: value.is_instance_of::<pyo3::exceptions::PyImportError>(),
        column: None,
    }
}

fn errors(py: Python<'_>) -> PyResult<Bound<'_, PyModule>> {
    py.import("pietto.execution._errors")
}

/// The package's `Failure`.
pub(crate) fn py_failure<'py>(py: Python<'py>, f: &Failure) -> PyResult<Bound<'py, PyAny>> {
    let names = PyDict::new(py);
    if let Some(premise) = &f.premise {
        names.set_item("relation", (&premise.namespace, &premise.name))?;
        match &premise.subject {
            PremiseSubject::Relation => {}
            PremiseSubject::Field(field) => names.set_item("field", field)?,
            PremiseSubject::Key(fields) => {
                names.set_item("key_fields", PyTuple::new(py, fields)?)?;
            }
        }
        names.set_item("count", premise.count)?;
        if let Some((found, expected)) = &premise.types {
            names.set_item("found_type", found)?;
            names.set_item("expected_type", expected)?;
        }
        names.set_item("function", premise.view.as_ref().map(|view| &view.function))?;
    } else if let Some(column) = &f.column {
        names.set_item("field", column)?;
    }
    if let Some((rule, kind)) = &f.rule {
        names.set_item("rule", rule)?;
        names.set_item("rule_kind", kind)?;
    }
    let view = f.premise.as_ref().and_then(|p| p.view.as_ref());
    if let Some(explanation) = (f.explanation.as_ref()).or_else(|| view?.explanation.as_ref()) {
        names.set_item("explanation", explanation)?;
    }
    errors(py)?.getattr("Failure")?.call(
        (
            &f.code,
            &f.category,
            &f.detail,
            &f.phase,
            &f.sqlstate,
            &f.cause,
        ),
        Some(&names),
    )
}

/// A tuple of the package's `RowSecurity`.
pub(crate) fn py_row_security<'py>(
    py: Python<'py>,
    rows: &[RowSecurity],
) -> PyResult<Bound<'py, PyTuple>> {
    let class = (py.import("pietto.execution._handle")?).getattr("RowSecurity")?;
    let rows = (rows.iter())
        .map(|row| class.call1((&row.relation, &row.role, &row.policies_of, row.active)))
        .collect::<PyResult<Vec<_>>>()?;
    PyTuple::new(py, rows)
}

/// The package's `Outcome`.
fn py_outcome<'py>(py: Python<'py>, o: &core::Outcome) -> PyResult<Bound<'py, PyAny>> {
    let primary = o.primary.as_ref().map(|p| py_failure(py, p)).transpose()?;
    let cleanup = (o.cleanup_failures.iter())
        .map(|f| py_failure(py, f))
        .collect::<PyResult<Vec<_>>>()?;
    let arguments = (
        &o.attempt,
        &o.route,
        &o.end,
        &o.source,
        &o.transaction,
        &o.delivery,
        &o.cleanup,
        &o.remote_source_use_end,
        o.rows,
        o.batches,
        o.bytes,
        o.deadline_expired,
    )
        .into_pyobject(py)?;
    let resources = (o.resources.as_ref())
        .map(|r| {
            let fields = PyDict::new(py);
            fields.set_item("input_bytes", r.input_bytes)?;
            fields.set_item("memory_bytes", r.memory_bytes)?;
            fields.set_item("threads", r.threads)?;
            let class = py
                .import("pietto.execution._access")?
                .getattr("DuckDBArrowResources")?;
            class.call((), Some(&fields))
        })
        .transpose()?;
    let arguments = arguments.add((
        o.cancel_requested,
        o.cancel_sent,
        o.cancel_observed,
        primary,
        PyTuple::new(py, cleanup)?,
        &o.premise_compliance,
        &o.native_definition_lifetime_exclusion,
        resources,
        PyTuple::new(py, &o.notes)?,
        py_row_security(py, &o.row_security)?,
    ))?;
    py.import("pietto.execution._handle")?
        .getattr("Outcome")?
        .call1(arguments.cast::<PyTuple>()?)
}

/// The package's exception for an ExecutionError, raised as Python raises it.
pub(crate) fn py_error(py: Python<'_>, error: &ExecutionError) -> PyErr {
    let built = || -> PyResult<Bound<'_, PyAny>> {
        let (class, failure, attempt, outcome) = match error {
            ExecutionError::RequestRejected(e) => {
                ("RequestRejected", &e.failure, &e.attempt, &e.outcome)
            }
            ExecutionError::AttemptFailed(e) => {
                ("AttemptFailed", &e.failure, &e.attempt, &e.outcome)
            }
            ExecutionError::HandleMisuse(e) => ("HandleMisuse", &e.failure, &e.attempt, &e.outcome),
            ExecutionError::ExecutionErrorBase(e) => {
                ("ExecutionError", &e.failure, &e.attempt, &e.outcome)
            }
        };
        let keywords = PyDict::new(py);
        keywords.set_item("attempt", attempt)?;
        keywords.set_item(
            "outcome",
            outcome.as_deref().map(|o| py_outcome(py, o)).transpose()?,
        )?;
        errors(py)?
            .getattr(class)?
            .call((py_failure(py, failure)?,), Some(&keywords))
    };
    match built() {
        Ok(instance) => PyErr::from_value(instance),
        Err(error) => error,
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// `_dropped`, the finalizer's callback: holds the attempt, never the handle.
#[pyclass(frozen, module = "pietto._native")]
struct Dropped(Arc<core::ResultHandle>);

#[pymethods]
impl Dropped {
    /// A garbage-collection callback: no I/O and no lock, only a snapshot.
    fn __call__(&self, py: Python<'_>) -> PyResult<()> {
        let warning = core::_dropped(&*self.0._owner, &self.0._route);
        let outcome = py_outcome(py, &warning.outcome)?;
        let module = py.import("pietto.execution._handle")?;
        let class = module.getattr("UnclosedHandleWarning")?;
        let warning = class.call1((outcome,))?;
        // As `warnings.warn` in Python's `_dropped` (its line after the comment) attributes it:
        // that location, module, registry and source line, never weakref's frame.
        let code = module.getattr("_dropped")?.getattr("__code__")?;
        let line = code.getattr("co_firstlineno")?.extract::<u32>()? + 2;
        let globals = module.dict();
        let registry =
            globals.call_method1("setdefault", ("__warningregistry__", PyDict::new(py)))?;
        py.import("warnings")?.call_method1(
            "warn_explicit",
            (
                warning,
                class,
                code.getattr("co_filename")?,
                line,
                module.getattr("__name__")?,
                registry,
                globals,
            ),
        )?;
        Ok(())
    }
}

/// The target of the Python thread that stands for the attempt's own thread ([`core::OwnerThread`]):
/// it holds the attempt until that thread ends, as Python's timer held the owner, so a dropped
/// handle keeps its session until then and interpreter exit waits for it (a non-daemon thread).
#[pyclass(frozen, module = "pietto._native")]
struct Holder(Mutex<Option<(Arc<core::ResultHandle>, std::sync::mpsc::Receiver<()>)>>);

#[pymethods]
impl Holder {
    fn __call__(&self, py: Python<'_>) {
        let held = lock(&self.0).take();
        // The attempt may be the last reference: its owner closes the connection here.
        py.detach(move || {
            if let Some((_attempt, ended)) = held {
                let _ = ended.recv();
            }
        });
    }
}

/// One attempt of one compiled query on one route; execute() creates it unopened. Use it as a
/// context manager (``with``) or iterate it: entering, or the first ``next()``, connects; each
/// ``next()`` returns a ResultBatch; the end of the result commits and closes. close() before the
/// end stops early and rolls back. ``pyarrow.schema(handle)`` returns the schema of its batches
/// without opening or consuming the attempt. Use it from one thread; ``cancel()`` is the sole
/// operation a controller thread may call while another thread consumes the handle.
#[pyclass(frozen, weakref, subclass, name = "ResultHandle")]
pub(crate) struct ResultHandle {
    inner: Arc<core::ResultHandle>,
    /// The `weakref.finalize` that the attempt's arming holds (py `self._finalizer`).
    finalizer: Mutex<Option<Py<PyAny>>>,
    /// The handle of the running [`Holder`] thread, joined once the attempt closed (py
    /// `self._timer.join`).
    thread: Mutex<Option<Py<PyAny>>>,
    /// Where the steps of a `postgres_rows` attempt run while their caller waits for them.
    steps: Mutex<Option<Steps>>,
}

impl ResultHandle {
    /// Mirror the attempt's arming as Python's `_arm`/`_settle` do on `self._finalizer`, and its
    /// owner's thread: started as the owner started it, joined once the attempt settled.
    fn sync(slf: &Bound<'_, Self>) -> PyResult<()> {
        let py = slf.py();
        let this = slf.get();
        let armed = *lock(&this.inner._finalizer);
        let mut finalizer = lock(&this.finalizer);
        match (armed, finalizer.as_ref()) {
            (true, None) => {
                let callback = Dropped(this.inner.clone());
                let made = py
                    .import("weakref")?
                    .getattr("finalize")?
                    .call1((slf, callback))?;
                *finalizer = Some(made.unbind());
            }
            (false, Some(made)) => {
                made.bind(py).call_method0("detach")?;
                *finalizer = None;
            }
            _ => {}
        }
        drop(finalizer);
        let inner = this.inner.clone();
        if let Some(owned) = py.detach(move || inner._owner.take_thread()) {
            match Self::hold(py, this.inner.clone(), owned) {
                Ok(thread) => *lock(&this.thread) = Some(thread.unbind()),
                // No thread or memory is left: the attempt runs on, and its finalizer closes it.
                Err(error)
                    if error.is_instance_of::<PyRuntimeError>(py)
                        || error.is_instance_of::<PyMemoryError>(py) => {}
                Err(error) => return Err(error),
            }
        }
        if !armed {
            let steps = lock(&this.steps).take();
            py.detach(|| steps.map(Steps::end));
            // Taken out first: the join waits for a thread that takes the GIL to end. The owner
            // already waited up to 3 s for its own thread (py `self._timer.join(timeout=3)`).
            let thread = lock(&this.thread).take();
            if let Some(thread) = thread {
                thread.bind(py).call_method1("join", (3,))?;
            }
        }
        Ok(())
    }

    /// Start the [`Holder`] thread as `threading.Thread.start()` does, which exit waits for unless
    /// it is a daemon, but without that method's wait: a thread that finds no memory for its first
    /// Python frame never says that it runs, so the wait has no end.
    fn hold<'py>(
        py: Python<'py>,
        attempt: Arc<core::ResultHandle>,
        owned: core::OwnerThread,
    ) -> PyResult<Bound<'py, PyAny>> {
        // `threading.Thread` takes the flag from the thread that starts it.
        let opener = py.import("threading")?.call_method0("current_thread")?;
        let daemon = owned.daemon || opener.getattr("daemon")?.is_truthy()?;
        let keywords = PyDict::new(py);
        keywords.set_item("daemon", daemon)?;
        let held = Holder(Mutex::new(Some((attempt, owned.ended))));
        py.import("_thread")?
            .getattr("start_joinable_thread")?
            .call((held,), Some(&keywords))
    }

    /// A step of the attempt without the GIL, then the arming mirrored. An exception of a signal
    /// handler that ended the step ([`Self::watched`]) leaves the call in its place.
    fn step<T: Send + 'static>(
        slf: &Bound<'_, Self>,
        run: impl FnOnce(&core::ResultHandle) -> Result<T, ExecutionError> + Send + 'static,
    ) -> PyResult<T> {
        let py = slf.py();
        let this = slf.get();
        // No Python code before this: a signal there would skip the step, and `close` is one.
        let (result, raised) = if this.inner._route == "postgres_rows" {
            py.detach(move || this.watched(run))
        } else {
            (py.detach(move || run(&this.inner)), None)
        };
        let synced = Self::sync(slf);
        let Some(error) = raised.or(synced.err()) else {
            return result.map_err(|error| py_error(py, &error));
        };
        // `with` calls no `__exit__` for an exception that leaves `__enter__`, although the attempt
        // can be open by then: a signal came as it opened, or while Python code ran in `sync`.
        let (name, exception) = caught(py, &error);
        py.detach(|| this.inner.__exit__(Some((&name, exception))));
        let _ = Self::sync(slf);
        Err(error)
    }

    /// `run` on the thread of [`Steps`], while this one runs the handlers of the signals that come,
    /// if it is Python's main thread: a wait for the server hears of none, and with TLS not even
    /// that one came. A handler that raises, as Ctrl-C's does, ends the attempt, and its exception is
    /// returned beside what `run` then gives.
    fn watched<T: Send + 'static>(
        &self,
        run: impl FnOnce(&core::ResultHandle) -> T + Send + 'static,
    ) -> (T, Option<PyErr>) {
        let (ended, step) = channel();
        let inner = self.inner.clone();
        let job: Job = Box::new(move || {
            let ran = catch_unwind(AssertUnwindSafe(|| run(&inner)));
            // The caller's reference is the last one, not this thread's.
            drop(inner);
            let _ = ended.send(ran);
        });
        let mut steps = lock(&self.steps);
        if (steps.as_ref()).is_none_or(|steps| steps.process != std::process::id()) {
            *steps = Steps::start();
        }
        // With no thread to be had the step runs here.
        let left = match &*steps {
            Some(steps) => steps.jobs.send(job).err().map(|SendError(job)| job),
            None => Some(job),
        };
        drop(steps);
        if let Some(job) = left {
            job();
        }
        let mut raised = None;
        let ran = loop {
            match step.recv_timeout(SIGNALS) {
                Ok(ran) => break ran,
                Err(RecvTimeoutError::Disconnected) => panic!("the thread of the steps ended"),
                Err(RecvTimeoutError::Timeout) => {}
            }
            // None once the interpreter ends, which waits for no daemon thread.
            let signal = Python::try_attach(|py| {
                let error = py.check_signals().err()?;
                Some((caught(py, &error), error))
            });
            if raised.is_none()
                && let Some(((name, exception), error)) = signal.flatten()
            {
                self.inner.interrupt((&name, exception));
                raised = Some(error);
            }
        };
        (ran.unwrap_or_else(|panic| resume_unwind(panic)), raised)
    }
}

/// What an outcome says of an exception: the name of its type, and whether it is an `Exception`.
fn caught(py: Python<'_>, error: &PyErr) -> (String, bool) {
    let name = type_name(error.value(py)).unwrap_or_default();
    (
        name,
        error.is_instance_of::<pyo3::exceptions::PyException>(py),
    )
}

/// How often [`ResultHandle::watched`] looks for a signal.
const SIGNALS: Duration = Duration::from_millis(50);

type Job = Box<dyn FnOnce() + Send>;

/// The thread of an attempt's steps, one for all: a new one for each makes the reading of many
/// batches more than twice as slow. A fork leaves it behind, so its process is kept with it.
struct Steps {
    process: u32,
    jobs: Sender<Job>,
    thread: std::thread::JoinHandle<()>,
}

impl Steps {
    fn start() -> Option<Self> {
        let (jobs, queue) = channel::<Job>();
        let thread = std::thread::Builder::new()
            .name("pietto-steps".to_owned())
            // As much as the main thread has.
            .stack_size(8 << 20)
            .spawn(move || queue.into_iter().for_each(|job| job()));
        Some(Self {
            process: std::process::id(),
            jobs,
            thread: thread.ok()?,
        })
    }

    /// Ends the thread, so that a program without an open attempt has none of Pietto's.
    fn end(self) {
        drop(self.jobs);
        if self.process == std::process::id() {
            let _ = self.thread.join();
        }
    }
}

#[pymethods]
impl ResultHandle {
    #[new]
    #[pyo3(signature = (*_arguments, **_keywords))]
    fn new(
        _arguments: &Bound<'_, PyTuple>,
        _keywords: Option<&Bound<'_, PyDict>>,
    ) -> PyResult<Self> {
        Err(PyTypeError::new_err(
            "ResultHandle objects are created by execute()",
        ))
    }

    fn __reduce_ex__(&self, _protocol: &Bound<'_, PyAny>) -> PyResult<()> {
        Err(PyTypeError::new_err(
            "ResultHandle cannot be pickled or copied",
        ))
    }

    #[getter]
    fn attempt(&self) -> String {
        self.inner.attempt()
    }

    #[getter]
    fn route(&self) -> String {
        self.inner.route()
    }

    // These four take the owner's lock detached: a consuming thread holds it while it opens,
    // and opening takes the GIL (the filesystem codec's hook, the pin check), so waiting for the
    // lock while attached would deadlock a second thread that asks.
    #[getter]
    fn closed(&self, py: Python<'_>) -> bool {
        let inner = self.inner.clone();
        py.detach(move || inner.closed())
    }

    #[getter]
    fn outcome<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        let inner = self.inner.clone();
        py_outcome(py, &py.detach(move || inner.outcome()))
    }

    /// The Arrow schema of this attempt's batches, without I/O.
    fn __arrow_c_schema__<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyCapsule>> {
        let inner = self.inner.clone();
        let schema = py
            .detach(move || inner.__arrow_c_schema__())
            .map_err(|misuse| py_error(py, &ExecutionError::HandleMisuse(Arc::new(misuse))))?;
        arrow_ffi::schema_capsule(py, &schema).map_err(|error| {
            let refusal = pietto_execution::execution::_errors::schema_failure(&raised(py, &error));
            py_error(
                py,
                &ExecutionError::HandleMisuse(Arc::new(
                    pietto_execution::execution::_errors::HandleMisuse {
                        failure: refusal.raised(),
                        attempt: Some(self.inner.attempt()),
                        outcome: None,
                    },
                )),
            )
        })
    }

    fn __enter__(slf: Bound<'_, Self>) -> PyResult<Bound<'_, Self>> {
        Self::step(&slf, |inner| inner.__enter__().map(drop))?;
        Ok(slf)
    }

    fn __iter__(slf: Bound<'_, Self>) -> Bound<'_, Self> {
        slf
    }

    fn __next__(slf: &Bound<'_, Self>) -> PyResult<Option<ResultBatch>> {
        let batch = Self::step(slf, |inner| inner.__next__())?;
        Ok(batch.map(ResultBatch))
    }

    /// Close the attempt; idempotent. Before the end this stops early.
    fn close(slf: &Bound<'_, Self>) -> PyResult<()> {
        Self::step(slf, |inner| {
            inner.close();
            Ok(())
        })
    }

    /// Request cancellation; the sole cross-thread handle operation.
    ///
    /// It returns ``None``. Its settled requested/sent/observed facts and
    /// terminal winner are in ``outcome``; a late request selects no other terminal.
    fn cancel(&self, py: Python<'_>) {
        let inner = self.inner.clone();
        py.detach(move || inner.cancel());
    }

    fn __exit__(
        slf: &Bound<'_, Self>,
        _kind: &Bound<'_, PyAny>,
        error: &Bound<'_, PyAny>,
        _traceback: &Bound<'_, PyAny>,
    ) -> PyResult<bool> {
        let error = if error.is_none() {
            None
        } else {
            let exception = error.is_instance_of::<pyo3::exceptions::PyException>();
            Some((type_name(error)?, exception))
        };
        Self::step(slf, move |inner| {
            Ok(inner.__exit__(error.as_ref().map(|(name, e)| (name.as_str(), *e))))
        })
    }

    fn __repr__(&self, py: Python<'_>) -> String {
        let inner = self.inner.clone();
        py.detach(move || inner.__repr__())
    }
}

/// One checked batch of result rows, owned by the caller.
///
/// Export it through the Arrow PyCapsule interface, for example with
/// ``pyarrow.record_batch(batch)``; the imported Arrow batch shares its
/// buffers and stays valid after the batch is closed. Close it (or use it as
/// a context manager) when done.
#[pyclass(frozen, subclass, name = "ResultBatch")]
pub(crate) struct ResultBatch(pub(crate) Arc<core::ResultBatch>);

impl ResultBatch {
    /// py `_export`: a closed batch is PIE-R4002; an export that raised is `batch_failure`.
    fn export<'py, T>(
        &self,
        py: Python<'py>,
        run: impl FnOnce(&core::Managed) -> Result<T, Box<Raised>>,
    ) -> PyResult<T> {
        let managed = self
            .0
            ._export()
            .map_err(|misuse| py_error(py, &ExecutionError::HandleMisuse(Arc::new(misuse))))?;
        run(managed).map_err(|error| {
            let misuse = core::ResultBatch::_refused(&error);
            py_error(py, &ExecutionError::HandleMisuse(Arc::new(misuse)))
        })
    }
}

#[pymethods]
impl ResultBatch {
    #[new]
    #[pyo3(signature = (*_arguments, **_keywords))]
    fn new(
        _arguments: &Bound<'_, PyTuple>,
        _keywords: Option<&Bound<'_, PyDict>>,
    ) -> PyResult<Self> {
        Err(PyTypeError::new_err(
            "ResultBatch objects are returned by a ResultHandle",
        ))
    }

    #[getter]
    fn num_rows(&self) -> i64 {
        self.0.num_rows()
    }

    #[getter]
    fn closed(&self) -> bool {
        self.0.closed()
    }

    /// A stored batch's binding schema. A DuckDB batch asks its PyArrow RecordBatch, as
    /// `DuckDBBatch.__arrow_c_schema__` does (PyArrow 26's has no such method: AttributeError).
    fn __arrow_c_schema__<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        self.export(py, |managed| {
            let schema = match managed {
                core::Managed::DuckDB(_) => None,
                core::Managed::Stored(..) => Some(managed.__arrow_c_schema__()?),
            };
            let exported = || match schema {
                None => py
                    .import("pyarrow")?
                    .getattr("RecordBatch")?
                    .call_method1(
                        "_import_from_c_capsule",
                        arrow_ffi::array_capsules(py, managed)?,
                    )?
                    .call_method0("__arrow_c_schema__"),
                Some(schema) => Ok(arrow_ffi::schema_capsule(py, &schema)?.into_any()),
            };
            exported().map_err(|error| Box::new(raised(py, &error)))
        })
    }

    /// Without a requested schema the batch's own capsules. With one, a stored batch's as they
    /// are once the request equals its binding's schema (`ManagedBatch`'s `_request`); a DuckDB
    /// batch's through PyArrow's `RecordBatch.__arrow_c_array__(requested_schema)` over the same
    /// buffers (its cast), as the Python route's PyArrow batch answers.
    #[pyo3(signature = (requested_schema=None))]
    fn __arrow_c_array__<'py>(
        &self,
        py: Python<'py>,
        requested_schema: Option<Bound<'py, PyAny>>,
    ) -> PyResult<Bound<'py, PyAny>> {
        self.export(py, |managed| {
            let cast = match managed {
                core::Managed::Stored(..) => {
                    let requested = requested_schema.map(|r| arrow_ffi::import_schema(&r));
                    managed._request(requested)?;
                    None
                }
                core::Managed::DuckDB(_) => requested_schema,
            };
            let exported = || {
                let capsules = arrow_ffi::array_capsules(py, managed)?;
                match cast {
                    None => capsules.into_bound_py_any(py),
                    Some(requested) => py
                        .import("pyarrow")?
                        .getattr("RecordBatch")?
                        .call_method1("_import_from_c_capsule", capsules)?
                        .call_method1("__arrow_c_array__", (requested,)),
                }
            };
            exported().map_err(|error| Box::new(raised(py, &error)))
        })
    }

    fn close(&self) {
        self.0.close();
    }

    /// `copy.copy` as the Python class's slots copy: a new batch over the same managed batch
    /// (closing either closes a stored one for both), closed if this one is.
    fn __copy__(&self) -> Self {
        let twin = core::_batch(self.0._managed.clone());
        if self.0.closed() {
            twin.close();
        }
        ResultBatch(twin)
    }

    /// Deepcopy and pickle as the Python class's slots do: a new batch over the same rows (a
    /// PyArrow RecordBatch in between, as a DuckDB batch's `_managed` holds one there), closed if
    /// this one is. A stored batch's `ManagedBatch` holds its binding, which does not pickle.
    fn __reduce__<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        if let core::Managed::Stored(_) = self.0._managed {
            return Err(PyTypeError::new_err("cannot pickle 'mappingproxy' object"));
        }
        let capsules = arrow_ffi::array_capsules(py, &self.0._managed)?;
        let batch = py
            .import("pyarrow")?
            .getattr("RecordBatch")?
            .call_method1("_import_from_c_capsule", capsules)?;
        let rebuild = py.import("pietto._native")?.getattr("_result_batch")?;
        (rebuild, (batch, self.0.closed())).into_bound_py_any(py)
    }

    fn __enter__(slf: Bound<'_, Self>) -> Bound<'_, Self> {
        slf
    }

    fn __exit__(
        &self,
        _kind: &Bound<'_, PyAny>,
        _error: &Bound<'_, PyAny>,
        _traceback: &Bound<'_, PyAny>,
    ) -> bool {
        self.0.__exit__()
    }

    fn __repr__(&self) -> String {
        self.0.__repr__()
    }
}

/// `pietto.execution.CompiledChecks`: the data rules of a project, compiled for one target.
#[pyclass(frozen, module = "pietto.execution._check")]
pub(crate) struct CompiledChecks(pub(crate) Arc<checks::CompiledChecks>);

#[pymethods]
impl CompiledChecks {
    /// The target that the rules were compiled for.
    #[getter]
    fn dialect(&self) -> &str {
        &self.0.dialect
    }

    /// The rules in order, each `(module, name, kind)`.
    #[getter]
    fn rules<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        let rules = (self.0.identities.iter())
            .map(|rule| (text(py, &rule.module)?, &rule.name, &rule.kind).into_pyobject(py))
            .collect::<PyResult<Vec<_>>>()?;
        PyTuple::new(py, rules)
    }

    fn __reduce_ex__(&self, _protocol: &Bound<'_, PyAny>) -> PyResult<()> {
        let refusal = "CompiledChecks cannot be pickled or copied; compile again";
        Err(PyTypeError::new_err(refusal))
    }

    fn __repr__(&self) -> String {
        let count = self.0.identities.len();
        format!(
            "CompiledChecks(dialect='{}', rules=<{count}>)",
            self.0.dialect
        )
    }
}

/// A `str` that keeps its lone surrogates.
fn text<'py>(py: Python<'py>, text: &pyvalue::PyStr) -> PyResult<Bound<'py, PyAny>> {
    PyBytes::new(py, text.as_surrogatepass_bytes())
        .call_method1("decode", ("utf-8", "surrogatepass"))
}

/// A value of a sample as the Python value of its type.
fn sampled<'py>(py: Python<'py>, value: &Sql) -> PyResult<Bound<'py, PyAny>> {
    let datetime = || py.import("datetime");
    match value {
        Sql::None => Ok(py.None().into_bound(py)),
        Sql::Bool(value) => value.into_bound_py_any(py),
        Sql::Int(value) => (py.get_type::<PyInt>()).call1((value.decimal_unlimited(),)),
        Sql::Float(value) => value.into_bound_py_any(py),
        Sql::Str(value) => text(py, value),
        Sql::Decimal(value) => {
            let class = py.import("decimal")?.getattr("Decimal")?;
            class.call1((value.to_sci_string(),))
        }
        Sql::Date(date) => {
            let class = datetime()?.getattr("date")?;
            class.call1((date.year, date.month, date.day))
        }
        Sql::Datetime(value, zone) => {
            let date = value.date;
            let day = (date.year, date.month, date.day);
            let class = datetime()?.getattr("datetime")?;
            let utc = match zone {
                Some(_) => Some(datetime()?.getattr("timezone")?.getattr("utc")?),
                None => None,
            };
            class.call1((
                day.0,
                day.1,
                day.2,
                value.hour,
                value.minute,
                value.second,
                value.microsecond,
                utc,
            ))
        }
        Sql::Timedelta {
            days,
            seconds,
            microseconds,
        } => {
            let class = datetime()?.getattr("timedelta")?;
            class.call1((days, seconds, microseconds))
        }
        Sql::Uuid(value) => {
            let fields = PyDict::new(py);
            fields.set_item("bytes", PyBytes::new(py, &value.to_be_bytes()))?;
            let class = py.import("uuid")?.getattr("UUID")?;
            class.call((), Some(&fields))
        }
        Sql::Bytes(value) => PyBytes::new(py, value).into_bound_py_any(py),
        // No target gives another type for a column of a source or of a rule's query.
        other => other.repr().into_bound_py_any(py),
    }
}

/// `pietto.execution.check` of rules that this extension compiled: `(results, route, elapsed)`,
/// each result as the fields of `CheckResult` but its `status`, in their order. A refusal and a
/// failed attempt are raised as the package's classes.
#[pyfunction]
#[allow(clippy::too_many_arguments)] // the Python function's
pub(crate) fn check<'py>(
    py: Python<'py>,
    rules: &Bound<'py, CompiledChecks>,
    route: &Bound<'py, PyAny>,
    access: &Bound<'py, PyAny>,
    premise: &Bound<'py, PyAny>,
    limits: &Bound<'py, PyAny>,
    samples: &Bound<'py, PyAny>,
    resources: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyAny>> {
    let rules = rules.get().0.clone();
    let route = value(py, route, 0)?;
    let access = value(py, access, 0)?;
    let premise = value(py, premise, 0)?;
    let limits = value(py, limits, 0)?;
    let samples = value(py, samples, 0)?;
    let resources = value(py, resources, 0)?;
    let (supported, unsupported) = crate::_native::compatibility(py)?;
    if let Some(raised) = unsupported {
        let refusal = crate::_native::request_failed(py, &raised, true);
        let refusal = ExecutionError::RequestRejected(Arc::new(refusal));
        return Err(py_error(py, &refusal));
    }
    let report = py.detach(|| {
        on_command_stack(|| {
            checks::check(
                &rules, &route, &access, &premise, &limits, &samples, &resources, &supported,
            )
        })
    });
    let report = report.map_err(|error| py_error(py, &error))?;
    let results = (report.results.iter())
        .map(|(rule, found)| {
            let rows = (found.samples.iter())
                .map(|row| {
                    let row = row.iter().map(|cell| sampled(py, cell));
                    PyTuple::new(py, row.collect::<PyResult<Vec<_>>>()?)
                })
                .collect::<PyResult<Vec<_>>>()?;
            let failure = found.failure.as_ref().map(|found| py_failure(py, found));
            (
                text(py, &rule.module)?,
                &rule.name,
                &rule.kind,
                (text(py, &rule.source.0)?, &rule.source.1),
                &rule.relation,
                PyTuple::new(py, &rule.columns)?,
                found.violations,
                found.seconds,
                PyTuple::new(py, &rule.sample_columns)?,
                PyTuple::new(py, rows)?,
                failure.transpose()?,
            )
                .into_bound_py_any(py)
        })
        .collect::<PyResult<Vec<_>>>()?;
    (PyTuple::new(py, results)?, &report.route, report.seconds).into_bound_py_any(py)
}

/// `ResultBatch.__reduce__`'s reconstructor: a batch over `batch`'s rows. Only an exact
/// `pyarrow.RecordBatch`, as `__reduce__` passes: its capsule pair is fresh and matched, where any
/// other object's pair would be trusted to describe its own array (the C data interface's trust).
#[pyfunction]
pub(crate) fn _result_batch(batch: &Bound<'_, PyAny>, closed: bool) -> PyResult<ResultBatch> {
    let pyarrow = loaded(batch.py(), "pyarrow.lib")?;
    if !exact(batch, pyarrow.as_ref(), "RecordBatch")? {
        let text = "_result_batch takes a pyarrow.RecordBatch";
        return Err(PyTypeError::new_err(text));
    }
    let batch = arrow_ffi::import_batch(batch)?;
    let managed = core::Managed::DuckDB(Arc::new(
        pietto_exec::_project::project_duckdb_result::DuckDBBatch { _batch: batch },
    ));
    let rebuilt = core::_batch(managed);
    if closed {
        rebuilt.close();
    }
    Ok(ResultBatch(rebuilt))
}

/// `pietto.execution.execute` of a query this extension compiled or loaded (the shell checks
/// that, and passes its keyword arguments with their defaults applied): `("ok", handle)` or
/// `("request", Failure)`.
#[pyfunction]
#[allow(clippy::too_many_arguments)] // execute's arguments, in its order
pub(crate) fn execute<'py>(
    py: Python<'py>,
    query: &Bound<'py, PyAny>,
    route: &Bound<'py, PyAny>,
    access: &Bound<'py, PyAny>,
    premise: &Bound<'py, PyAny>,
    limits: &Bound<'py, PyAny>,
    isolation: &Bound<'py, PyAny>,
    values: &Bound<'py, PyAny>,
    parameters: &Bound<'py, PyAny>,
    resources: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyAny>> {
    let arguments = [
        value(py, query, 0)?,
        value(py, route, 0)?,
        value(py, access, 0)?,
        value(py, premise, 0)?,
        value(py, limits, 0)?,
        value(py, isolation, 0)?,
        value(py, values, 0)?,
        value(py, parameters, 0)?,
        value(py, resources, 0)?,
    ];
    let (supported, unsupported) = crate::_native::compatibility(py)?;
    let [
        query,
        route,
        access,
        premise,
        limits,
        isolation,
        values,
        parameters,
        resources,
    ] = &arguments;
    let prepared = py.detach(|| {
        on_command_stack(|| {
            core::execute(
                query, route, access, premise, limits, isolation, values, parameters, resources,
                &supported,
            )
        })
    });
    // The local routes compare it right after the binding checks (BindingError
    // COMPILED_COMPATIBILITY); Python computes it there, inside the route's `try`.
    let compared = |error: &pietto_execution::execution::_errors::RequestRejected| {
        error.failure.detail.as_deref() == Some("code_identity_mismatch")
    };
    match (prepared, unsupported) {
        (Err(error), Some(raised)) if compared(&error) => {
            crate::_native::request_refusal(py, &crate::_native::request_failed(py, &raised, true))
        }
        (Err(error), _) => crate::_native::request_refusal(py, &error),
        (Ok(_), Some(raised)) => {
            crate::_native::request_refusal(py, &crate::_native::request_failed(py, &raised, true))
        }
        (Ok(inner), None) => {
            let handle = ResultHandle {
                inner,
                finalizer: Mutex::new(None),
                thread: Mutex::new(None),
                steps: Mutex::new(None),
            };
            ("ok", handle).into_bound_py_any(py)
        }
    }
}
