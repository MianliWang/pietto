//! `pietto._native`, the PyO3 shell and composition root (r19 2.2, blueprint 2.2 and 2.6):
//! the build-time route table and the panic policy. No Pietto logic lives here: each seam
//! assembles its context from the product crates, calls them and returns bytes that the
//! Python shell writes. A seam is reachable only through a route key routes.txt claims.
// Blueprint 2.4: the only unsafe code is the Arrow PyCapsule import in `arrow_ffi`, each block
// allowed and explained; anything else is still refused.
#![deny(unsafe_code)]
#![recursion_limit = "1024"] // auto-trait checks walk deep, recursive type graphs

include!(concat!(env!("OUT_DIR"), "/routes.rs"));
include!(concat!(env!("OUT_DIR"), "/identity.rs"));

mod arrow_ffi;
mod execution;
mod interop;
#[cfg(unix)] // pietto.execution's job store imports fcntl
mod saved;
#[cfg(unix)] // pietto.execution's job store imports fcntl
mod saved_read;
mod workspace;

#[pyo3::pymodule]
mod _native {
    use pietto_cli_core::cli::on_command_stack;
    use pyo3::prelude::*;
    use pyo3::types::{PyBytes, PyInt, PyString};

    /// pietto.execution's execute and its result objects (lead ruling R-W9-30).
    #[pymodule_export]
    use super::execution::{_result_batch, ResultBatch, ResultHandle, execute};

    /// pietto.interop's six functions (api.interop, PL.138 (2)).
    #[pymodule_export]
    use super::interop::{plot_line, plot_scatter, to_numpy, to_pandas, to_polars, to_scipy_csr};

    /// pietto.execution's create_reference_sink (api.execution).
    #[pymodule_export]
    use super::workspace::create_reference_sink;

    /// pietto.execution's workspace, saved-read release and publication calls (api.execution),
    /// where its job store imports.
    #[cfg(unix)]
    #[pymodule_export]
    use super::workspace::{
        create_workspace, inspect_job, new_consumer_identity, new_operation, open_workspace,
        operation_result, publish_saved_generation, release_saved_read, retire_generation,
    };

    /// pietto.execution's save, relay_live, save_recoverable and recover (api.execution), where
    /// its job store imports.
    #[cfg(unix)]
    #[pymodule_export]
    use super::saved::{PendingCleanup, recover, relay_live, save, save_recoverable};

    /// pietto.execution's open_saved_read and verified_export (api.execution), where its job
    /// store imports.
    #[cfg(unix)]
    #[pymodule_export]
    use super::saved_read::{
        SavedDelivery, SavedRead, VerifiedExport, open_saved_read, verified_export,
    };

    #[pymodule_init]
    fn init(module: &Bound<'_, PyModule>) -> PyResult<()> {
        // The filesystem codec is this interpreter's: a pair the crates serve stays in Rust (lane
        // fscodec), any other is CPython's own codec through `fs_decode`/`fs_encode` (R-W9-56).
        let sys = module.py().import("sys")?;
        let encoding: String = sys.call_method0("getfilesystemencoding")?.extract()?;
        let errors: String = sys.call_method0("getfilesystemencodeerrors")?.extract()?;
        let _ = FS_PAIR.set((encoding.clone(), errors.clone()));
        let host = pyvalue::os::FsHook {
            decode: fs_decode,
            encode: fs_encode,
        };
        pyvalue::os::set_fs_codec(&encoding, &errors, host)
            .map_err(pyo3::exceptions::PyImportError::new_err)?;
        // The Python classes' module and name. PyO3 names a type `<module or builtins>.<name>`
        // and CPython prints that tp_name in its messages ('X' object has no attribute ...);
        // setting `__name__` on the (mutable) heap type makes tp_name the bare name again.
        let classes = [
            ("ResultHandle", "pietto.execution._handle"),
            ("ResultBatch", "pietto.execution._handle"),
            #[cfg(unix)]
            ("SavedRead", "pietto.execution._saved_read"),
            #[cfg(unix)]
            ("VerifiedExport", "pietto.execution._verified_export"),
        ];
        for (class, owner) in classes {
            let class_object = module.getattr(class)?;
            class_object.setattr("__module__", owner)?;
            class_object.setattr("__name__", class)?;
        }
        // The default hook writes a thread-numbered line to fd 2, past sys.stderr; PyO3 still
        // raises PanicException with the payload, so the hook only has to stay silent.
        std::panic::set_hook(Box::new(|_| {}));
        // The execution routes' pinned drivers are this interpreter's question (R-W9-36).
        let _ = pietto_exec::_project::project_execution::PIN_CHECK
            .set(super::execution::pinned_modules);
        // The ADBC route's driver library is found the same way (R-W9-40).
        let _ = pietto_exec::_project::project_execution_postgres_adbc_native::DRIVER_LIBRARY
            .set(super::execution::adbc_driver_library);
        Ok(())
    }

    /// The route keys this build claims (the build-time route table).
    #[pyfunction]
    fn routes() -> Vec<&'static str> {
        super::ROUTES.to_vec()
    }

    /// Seam S-C2 (`project.emit.<dialect>`, `api.compiler`): `run_project_emit_sql` of
    /// `_project/project_sql_emission_cli.py` as `(exit_code, stdout, stderr, written)`, with
    /// the shell's `shutil.get_terminal_size().columns`; argparse text follows this interpreter's
    /// `sys.version_info` (lead ruling R-W9-45). Arguments and stderr are `PyStr`s, so a lone
    /// surrogate (a file name that is not UTF-8) is kept; a JSON document that would hold one
    /// raises `UnicodeEncodeError`, as Python's `canonical` does.
    #[pyfunction]
    fn run_project_emit_sql<'py>(
        py: Python<'py>,
        arguments: Vec<Bound<'py, PyString>>,
        #[pyo3(from_py_with = terminal_width)] columns: i64,
    ) -> PyResult<(i64, Bound<'py, PyBytes>, Bound<'py, PyAny>, bool)> {
        let info = py.version_info();
        let python = pietto_argparse::Version(info.major, info.minor, info.patch);
        let arguments = arguments.iter().map(py_str).collect::<PyResult<Vec<_>>>()?;
        let result = py.detach(move || {
            on_command_stack(move || {
                pietto_emit::_project::project_sql_emission_cli::run_project_emit_sql_at(
                    &arguments, columns, python,
                )
            })
        });
        // shortcut: the exception names no object or position (Python's names the owner's JSON
        // text); callers test only its type.
        let result = result.map_err(|error| {
            pyo3::exceptions::PyUnicodeEncodeError::new_err(("utf-8", "", 0, 0, error.message))
        })?;
        Ok((
            result.exit_code,
            PyBytes::new(py, &result.stdout),
            py_text(py, &result.stderr)?,
            result.written,
        ))
    }

    /// `shutil.get_terminal_size().columns` saturated to `i64::MAX`, as cli-core's `py_int` reads
    /// COLUMNS (w84 R-5): a wider width prints the same argparse text, and shutil's is never
    /// negative. A plain `i64` parameter raised OverflowError from COLUMNS=10**20.
    fn terminal_width(columns: &Bound<'_, PyAny>) -> PyResult<i64> {
        Ok(columns.cast::<PyInt>()?.extract().unwrap_or(i64::MAX))
    }

    /// `api.cli`: argparse's `parse_args` (`known`: `parse_known_args`) of `cli.py`'s parser
    /// `name` (`main`: `_build_parser()`, `check-json` or `emit-json`) on `arguments`, with the
    /// shell's `shutil.get_terminal_size().columns` and `_package_version()` (`version`), as this
    /// interpreter's argparse prints (R-W9-45). Returns `("ns", [(dest, value)], extras)`
    /// (`extras` None unless `known`), `("error", prog, usage, message)`: `error(message)` on the
    /// parser that failed, or `("print", text)`: help or the version for stdout, then `exit(0)`.
    /// Values are None, `bool`, `str` (the raw text of a `type=Path` argument), `list` and
    /// `tuple`; an argv `str` with lone surrogates keeps them.
    #[pyfunction]
    fn parse_cli<'py>(
        py: Python<'py>,
        name: &str,
        arguments: Vec<Bound<'py, PyString>>,
        #[pyo3(from_py_with = terminal_width)] columns: i64,
        known: bool,
        version: &str,
    ) -> PyResult<Bound<'py, PyTuple>> {
        use pietto_argparse::argparse::{Exit, Value as Arg};
        use pietto_cli_core::cli;
        fn converted<'py>(py: Python<'py>, value: &Arg) -> PyResult<Bound<'py, PyAny>> {
            let items = |items: &[Arg]| {
                items
                    .iter()
                    .map(|item| converted(py, item))
                    .collect::<PyResult<Vec<_>>>()
            };
            match value {
                Arg::None => Ok(py.None().into_bound(py)),
                Arg::Bool(flag) => flag.into_bound_py_any(py),
                Arg::Str(text) => py_text(py, text),
                Arg::List(list) => items(list)?.into_bound_py_any(py),
                Arg::Tuple(tuple) => Ok(PyTuple::new(py, items(tuple)?)?.into_any()),
            }
        }
        let mut parser = match name {
            "main" => cli::_build_parser(columns, version),
            "check-json" => cli::_build_check_json_parser(),
            "emit-json" => cli::_build_emit_sql_json_parser(),
            _ => return Err(PyValueError::new_err(format!("unknown parser: {name}"))),
        };
        let info = py.version_info();
        parser.set_python(pietto_argparse::Version(info.major, info.minor, info.patch));
        let arguments = arguments.iter().map(py_str).collect::<PyResult<Vec<_>>>()?;
        let parsed = if known {
            parser
                .parse_known_args(&arguments, columns)
                .map(|(namespace, extras)| (namespace, Some(extras)))
        } else {
            parser
                .parse_args(&arguments, columns)
                .map(|namespace| (namespace, None))
        };
        let text = |text: &pyvalue::PyStr| py_text(py, text);
        match parsed {
            Ok((namespace, extras)) => {
                let pairs = namespace
                    .0
                    .iter()
                    .map(|(dest, item)| Ok((dest, converted(py, item)?)))
                    .collect::<PyResult<Vec<_>>>()?;
                let extras = extras
                    .map(|extras| extras.iter().map(text).collect::<PyResult<Vec<_>>>())
                    .transpose()?;
                ("ns", pairs, extras).into_pyobject(py)
            }
            Err(Exit::Error {
                prog,
                usage,
                message,
            }) => ("error", prog, usage, text(&message)?).into_pyobject(py),
            Err(Exit::Print(help)) => ("print", help).into_pyobject(py),
        }
    }

    /// `api.cli`'s micro guard: the micros pietto-argparse's version table was read from,
    /// (first, last) per minor (`Version::READ`).
    #[pyfunction]
    fn argparse_versions() -> Vec<[(u8, u8, u8); 2]> {
        let triple = |version: pietto_argparse::Version| (version.0, version.1, version.2);
        pietto_argparse::Version::READ
            .iter()
            .map(|&(first, last)| [triple(first), triple(last)])
            .collect()
    }

    /// A `PyStr` as the Python `str` it is, lone surrogates kept.
    pub(crate) fn py_text<'py>(
        py: Python<'py>,
        text: &pyvalue::PyStr,
    ) -> PyResult<Bound<'py, PyAny>> {
        PyBytes::new(py, text.as_surrogatepass_bytes())
            .call_method1("decode", ("utf-8", "surrogatepass"))
    }

    /// A seam's Err: `main`'s `except UnicodeEncodeError` notice is Python's `UnicodeEncodeError`;
    /// any other Err is a defect in the product crate, since a captured write never fails.
    fn seam_error(error: &pietto_cli_core::cli::_StdoutWriteError) -> PyErr {
        match error.note.as_deref() {
            Some(note) if note == pietto_cli_core::cli::ENCODE_ERROR => {
                pyo3::exceptions::PyUnicodeEncodeError::new_err((
                    "utf-8",
                    "",
                    0,
                    0,
                    "surrogates not allowed",
                ))
            }
            _ => pyo3::exceptions::PyRuntimeError::new_err(format!("{error:?}")),
        }
    }

    /// A `cli.py` single-file entry: path, format or dialect, output path, check mode, settings.
    type FileSeam = fn(
        &pyvalue::PyStr,
        &str,
        Option<&pyvalue::PyStr>,
        Option<pietto_cli_core::cli::CheckMode>,
        &[(pyvalue::PyStr, pyvalue::PyStr)],
    ) -> pietto_cli_core::cli::Out<i64>;

    /// `py.detach(run)` on the command stack: no native seam recurses on its caller's stack
    /// (R-W9-44; a Windows main thread has 1 MiB).
    pub(crate) fn detached<T: Send>(py: Python<'_>, run: impl FnOnce() -> T + Send) -> T {
        py.detach(|| on_command_stack(run))
    }

    /// A Python `str`, lone surrogates kept (its `surrogatepass` UTF-8 bytes).
    pub(crate) fn py_str(text: &Bound<'_, PyString>) -> PyResult<pyvalue::PyStr> {
        let bytes: pyo3::pybacked::PyBackedBytes = text
            .call_method1("encode", ("utf-8", "surrogatepass"))?
            .extract()?;
        pyvalue::PyStr::from_surrogatepass_bytes(&bytes)
            .map_err(|_| pyo3::exceptions::PyValueError::new_err("not a str's UTF-8 bytes"))
    }

    /// `sys.getfilesystemencoding()` and `sys.getfilesystemencodeerrors()`, as init read them.
    static FS_PAIR: std::sync::OnceLock<(String, String)> = std::sync::OnceLock::new();

    /// `os.fsdecode(bytes)` through CPython's own codec, for a pair the crates do not serve
    /// (R-W9-56): `bytes.decode` of the process's pair is the call
    /// `PyUnicode_DecodeFSDefaultAndSize` makes for a codec that is not UTF-8, made here through
    /// PyO3's safe API so that the shell keeps no unsafe code.
    ///
    /// GIL rule (pyvalue's `FsHook`): the call attaches (takes the GIL) for its duration. Every
    /// native entry that reaches a conversion detaches (`py.detach`, `detached`) before it locks
    /// or spawns anything, and no entry waits while attached for a lock or a thread that a
    /// converting thread may hold (so the result handle's getters detach before they take the
    /// owner's lock), so no thread waits for the GIL while the GIL's holder waits for it.
    fn fs_decode(bytes: &[u8]) -> pyvalue::PyStr {
        let (encoding, errors) = FS_PAIR.get().expect("init reads the pair before the hook");
        Python::attach(|py| {
            let text = PyBytes::new(py, bytes).call_method1("decode", (encoding, errors))?;
            py_str(text.cast()?)
        })
        // POSIX CPython's filesystem errors handler is surrogateescape, which decodes every byte.
        .expect("surrogateescape decodes every byte string")
    }

    /// `os.fsencode(text)` through CPython's own codec, as `fs_decode`: `str.encode` of the
    /// process's pair is the call `PyUnicode_EncodeFSDefault` makes. Err is the codec's
    /// `UnicodeEncodeError` with its `str(exc)`.
    fn fs_encode(text: &pyvalue::PyStr) -> Result<Vec<u8>, pyvalue::PyError> {
        let (encoding, errors) = FS_PAIR.get().expect("init reads the pair before the hook");
        Python::attach(|py| {
            let encoded =
                py_text(py, text).and_then(|text| text.call_method1("encode", (encoding, errors)));
            match encoded {
                Ok(bytes) => Ok(bytes
                    .cast::<PyBytes>()
                    .expect("str.encode returns bytes")
                    .as_bytes()
                    .to_vec()),
                Err(error)
                    if error.is_instance_of::<pyo3::exceptions::PyUnicodeEncodeError>(py) =>
                {
                    Err(pyvalue::PyError {
                        kind: pyvalue::PyErrorKind::UnicodeEncodeError,
                        message: error
                            .value(py)
                            .str()
                            .and_then(|message| message.extract())
                            .expect("an encode error's message is text"),
                    })
                }
                Err(error) => panic!("the filesystem codec raised {error}"),
            }
        })
    }

    /// Seam S-1 (`file.check`, `file.explain`, `file.emit-sql.<dialect>`): `cli.py`'s
    /// `_run_check`, `_run_explain`, `_run_emit_sql_json` or `_run_emit_sql` (`seam` is `check`,
    /// `explain`, `emit-sql-json` or `emit-sql`) as `(exit_code, stdout, stderr)`; `option` is the
    /// output format or the dialect, `path` and `output_path` are `str(Path)`, `check_mode` is the
    /// mode's value. Every write of these entries is stderr first and stdout last, so the shell
    /// replays them in that order through its own writers. A path with a lone surrogate is
    /// kept (`PyStr`); the captured streams keep it (`surrogatepass`).
    #[pyfunction]
    fn run_file<'py>(
        py: Python<'py>,
        seam: &str,
        path: Bound<'py, PyString>,
        option: String,
        output_path: Option<Bound<'py, PyString>>,
        check_mode: Option<String>,
        settings: Vec<(Bound<'py, PyString>, Bound<'py, PyString>)>,
    ) -> PyResult<(i64, Bound<'py, PyBytes>, Bound<'py, PyBytes>)> {
        use pietto_cli_core::cli;
        use pyo3::exceptions::PyValueError;
        let run: FileSeam = match seam {
            "check" => {
                |path, format, _, mode, settings| cli::_run_check(path, format, mode, settings)
            }
            "explain" => {
                |path, format, _, mode, settings| cli::_run_explain(path, format, mode, settings)
            }
            "emit-sql-json" => cli::_run_emit_sql_json,
            "emit-sql" => cli::_run_emit_sql,
            _ => return Err(PyValueError::new_err(format!("unknown file seam: {seam}"))),
        };
        let check_mode = check_mode
            .map(|value| {
                cli::CheckMode::ALL
                    .iter()
                    .copied()
                    .find(|mode| mode.value() == value)
                    .ok_or_else(|| PyValueError::new_err(format!("unknown check mode: {value}")))
            })
            .transpose()?;
        let settings = settings
            .iter()
            .map(|(name, value)| Ok((py_str(name)?, py_str(value)?)))
            .collect::<PyResult<Vec<_>>>()?;
        let path = py_str(&path)?;
        let output_path = output_path.map(|text| py_str(&text)).transpose()?;
        let (exit_code, stdout, stderr) = py.detach(move || {
            on_command_stack(move || {
                cli::capture(|| run(&path, &option, output_path.as_ref(), check_mode, &settings))
            })
        });
        let exit_code = exit_code.map_err(|error| seam_error(&error))?;
        Ok((
            exit_code,
            PyBytes::new(py, &stdout),
            PyBytes::new(py, &stderr),
        ))
    }

    /// A `cli.py` path entry (project check, explain or fmt, file fmt or migrate) as
    /// `(exit_code, stdout, stderr)`: `seam` is `project-check`, `project-explain`,
    /// `project-relation-columns` (keys `project.check.check`, `project.emit.explain`,
    /// `project.check.relation-columns`; `output_format` is text or json), `project-fmt`
    /// (`project.check.fmt`; `write`), `fmt` (`file.fmt`; `check`, `write`) or `migrate`
    /// (`file.migrate`). `path` is `str(Path)`. As in `run_file`, stdout is written last, so the
    /// shell replays stderr first; a path with a lone surrogate is kept, as in `run_file`.
    #[pyfunction]
    fn run_path<'py>(
        py: Python<'py>,
        seam: &str,
        path: Bound<'py, PyString>,
        output_format: String,
        check: bool,
        write: bool,
    ) -> PyResult<(i64, Bound<'py, PyBytes>, Bound<'py, PyBytes>)> {
        use pietto_cli_core::cli;
        use pyo3::exceptions::PyValueError;
        let run: fn(&pyvalue::PyStr, &str, bool, bool) -> cli::Out<i64> = match seam {
            "project-check" => |path, format, _, _| cli::_run_project_check(path, format),
            "project-explain" => |path, format, _, _| cli::_run_project_explain(path, format),
            "project-relation-columns" => {
                |path, format, _, _| cli::_run_project_relation_columns(path, format)
            }
            "project-fmt" => |path, _, _, write| cli::_run_project_fmt(path, write),
            "fmt" => |path, _, check, write| cli::_run_fmt(path, check, write),
            "migrate" => |path, _, _, _| cli::_run_migrate(path),
            _ => return Err(PyValueError::new_err(format!("unknown path seam: {seam}"))),
        };
        let path = py_str(&path)?;
        let (exit_code, stdout, stderr) = py.detach(move || {
            on_command_stack(move || cli::capture(|| run(&path, &output_format, check, write)))
        });
        let exit_code = exit_code.map_err(|error| seam_error(&error))?;
        Ok((
            exit_code,
            PyBytes::new(py, &stdout),
            PyBytes::new(py, &stderr),
        ))
    }

    /// `api.lsp`: `_lsp.serve(sys.stdin.buffer, stdout, version=version)` when that stdin is
    /// descriptor 0 (the shell checks). As in Python, a thread reads descriptor 0 itself; each
    /// frame goes through `stdout`'s own `write` and `flush`, so a frame it still buffers is left
    /// to `main`'s last flush; `_report` writes through `sys.stderr`. Returns the exit code, or
    /// raises what a signal handler raised while the session waited for input.
    ///
    /// The server runs on the command stack (R-W9-44: a deep document must not exhaust a small
    /// caller stack); the caller's thread only answers its signal checks, as Python runs signal
    /// handlers on the main thread alone.
    #[pyfunction]
    fn serve_lsp(py: Python<'_>, stdout: Py<PyAny>, version: String) -> PyResult<i64> {
        use super::lsp;
        let (sender, receiver) = std::sync::mpsc::channel();
        // Left blocked at exit, as Python's daemon reader.
        std::thread::spawn(move || {
            pietto_lsp::_lsp::_read_frames(std::io::stdin(), |item| {
                let _ = sender.send(item);
            });
        });
        let (code, interrupt) = py.detach(move || {
            let (checks, check_requests) = std::sync::mpsc::channel();
            std::thread::scope(|scope| {
                let server = scope.spawn(move || {
                    on_command_stack(move || {
                        let interrupt = std::rc::Rc::new(std::cell::Cell::new(None));
                        let inbox = lsp::Inbox {
                            receiver,
                            checks,
                            interrupt: std::rc::Rc::clone(&interrupt),
                        };
                        let mut server = pietto_lsp::_lsp::_Server::new(
                            inbox,
                            lsp::Stream(stdout),
                            lsp::Stderr,
                            &version,
                        );
                        (server.run(), interrupt.take())
                    })
                });
                // Ends once the server has dropped `checks` (it returned or panicked).
                for reply in check_requests {
                    let _ = reply.send(Python::attach(|py| py.check_signals()));
                }
                server
                    .join()
                    .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
            })
        });
        interrupt.map_or(Ok(code), Err)
    }

    /// Route key `project.emit.bundle`: a query pietto-execution compiled or loaded. The shell's
    /// `CompiledQuery` keeps it as `_template`; `fields()` gives the other slots in `__slots__`
    /// order (origin, emission, main_emits, module, kind, name, dialect, release,
    /// literal_policy, slots, parameters).
    #[pyclass(frozen, module = "pietto._native")]
    pub(crate) struct CompiledTemplate(
        pub(crate) std::sync::Arc<pietto_execution::execution::_query::CompiledQuery>,
    );

    #[pymethods]
    impl CompiledTemplate {
        fn fields<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
            let query = &*self.0;
            let parameters = query
                ._parameters
                .iter()
                .map(|(name, tag, nullable)| (name, tag, *nullable).into_pyobject(py))
                .collect::<PyResult<Vec<_>>>()?;
            (
                &query._origin,
                query
                    ._emission
                    .as_deref()
                    .map(|bytes| PyBytes::new(py, bytes)),
                query._main_emits,
                py_text(py, &query._module)?,
                &query._kind,
                &query._name,
                &query._dialect,
                &query._release,
                &query._literal_policy,
                PyTuple::new(py, &query._slots)?,
                PyTuple::new(py, parameters)?,
            )
                .into_bound_py_any(py)
        }
    }

    use pietto_execution::execution::_errors::{self, RequestRejected};
    use pietto_execution::execution::_query;
    use pietto_execution::py::{Instance, Value};
    use pietto_project_base::_project::project_compiled_schema::Value as CompiledValue;
    use pyo3::IntoPyObjectExt;
    use pyo3::exceptions::{PyException, PyOSError, PyValueError};
    use pyo3::types::PyTuple;

    /// A `pietto.execution` argument as pietto-execution reads it: None, an exact `str` or
    /// `bytes`, else only its type (those calls refuse other objects by type).
    ///
    /// shortcut: `Other` carries no `repr()` as the bundle calls never read it; compute it (in
    /// the interpreter) when a seam whose refusal prints it is routed.
    fn value(arg: &Bound<'_, PyAny>) -> PyResult<Value> {
        Ok(if arg.is_none() {
            Value::None
        } else if arg.is_exact_instance_of::<PyString>() {
            Value::Str(py_str(arg.cast()?)?)
        } else if arg.is_exact_instance_of::<PyBytes>() {
            Value::Bytes(arg.extract()?)
        } else {
            Value::Other {
                type_name: arg.get_type().name()?.to_string(),
                repr: String::new(),
            }
        })
    }

    /// compile_query's `project` as `_checked_arguments` reads it:
    /// `isinstance(project, (str, os.PathLike))` is a path (its root comes from [`root`]).
    fn project_value(project: &Bound<'_, PyAny>) -> PyResult<Value> {
        let os = project.py().import("os")?;
        if project.is_instance_of::<PyString>() {
            return Ok(Value::Str(py_str(project.cast()?)?));
        }
        if !project.is_instance(&os.getattr("PathLike")?)? {
            return value(project);
        }
        Ok(Value::PathLike {
            type_name: project.get_type().name()?.to_string(),
            repr: String::new(),
            fspath: Box::new(Value::None),
        })
    }

    /// What `Path(project)` gives emit_live's `_prepare_emission_context`, past the argument checks.
    enum Root {
        /// A `str` root.
        Path(Value),
        /// It raised an OSError or ValueError: "Project root could not be pinned."
        Unpinned,
        /// It raised another Exception, which compile_query refuses as a RequestRejected.
        Raised(PyErr),
    }

    /// `Path(project)` of a checked `project`: `os.fspath` must give a `str` (pathlib raises
    /// TypeError for `bytes`).
    fn root(project: &Bound<'_, PyAny>, checked: Value) -> PyResult<Root> {
        let py = project.py();
        let Value::PathLike { type_name, .. } = checked else {
            return Ok(Root::Path(checked));
        };
        let raised = match py.import("os")?.call_method1("fspath", (project,)) {
            Ok(path) if path.is_instance_of::<PyString>() => {
                let fspath = Box::new(Value::Str(py_str(path.cast()?)?));
                return Ok(Root::Path(Value::PathLike {
                    type_name,
                    repr: String::new(),
                    fspath,
                }));
            }
            Ok(path) => pyo3::exceptions::PyTypeError::new_err(format!(
                "argument should be a str or an os.PathLike object where __fspath__ returns a \
                 str, not '{}'",
                path.get_type().name()?
            )),
            Err(error) => error,
        };
        Ok(
            if raised.is_instance_of::<PyOSError>(py) || raised.is_instance_of::<PyValueError>(py) {
                Root::Unpinned
            } else if raised.is_instance_of::<PyException>(py) {
                Root::Raised(raised)
            } else {
                return Err(raised);
            },
        )
    }

    /// compile_query's CompileRejected for an unpinned root: `_compiled` of the common failure.
    fn unpinned<'py>(py: Python<'py>, dialect: &str) -> PyResult<Bound<'py, PyAny>> {
        use pietto_emit::_project::project_sql_emission_cli as cli;
        let error = pietto_emit::_project::project_sql_emission_contract::InputError {
            kind: "project_root".to_owned(),
            message: "Project root could not be pinned.".into(),
            path: None,
        };
        let outcome = cli::_emission_failure("INPUT_REJECTED", &[], &[std::sync::Arc::new(error)]);
        let emission = cli::serialize_emission(
            &pietto_emit::py::EmissionOutcomeOrDuckDBEmissionOrSQLiteEmission::EmissionOutcome(
                outcome,
            ),
        );
        let document = pyvalue::json_read::loads_bytes(&emission, &mut Default::default())
            .expect("the serialized emission is JSON");
        let text = cli::_render_failure(&document, Some(dialect));
        (
            "compile",
            "INPUT_REJECTED",
            PyBytes::new(py, &emission),
            text.trim_end_matches('\n'),
        )
            .into_bound_py_any(py)
    }

    /// The shell's `supported_compatibility()`: `(*VERSIONS, semantic_build_identity())`.
    pub(crate) fn supported(values: Vec<Bound<'_, PyAny>>) -> PyResult<Vec<CompiledValue>> {
        values
            .iter()
            .map(|item| match item.extract::<i64>() {
                Ok(number) => Ok(CompiledValue::Int(number)),
                Err(_) => Ok(CompiledValue::Str(item.extract()?)),
            })
            .collect()
    }

    /// The shell's `supported_compatibility` called here: its values, or the Exception it raised
    /// with no values (which no template's compatibility equals). Python computes it after the
    /// argument checks, inside a refusal's `try`; each seam replays the exception at that point.
    pub(crate) fn compatibility(
        function: &Bound<'_, PyAny>,
    ) -> PyResult<(Vec<CompiledValue>, Option<PyErr>)> {
        match function.call0() {
            Ok(values) => Ok((supported(values.extract()?)?, None)),
            Err(error) if error.is_instance_of::<PyException>(function.py()) => {
                Ok((Vec::new(), Some(error)))
            }
            Err(error) => Err(error),
        }
    }

    /// RequestRejected(request_failure(error, preparing)) of a Python exception.
    pub(crate) fn request_failed(
        py: Python<'_>,
        error: &PyErr,
        preparing: bool,
    ) -> RequestRejected {
        RequestRejected::new(_errors::request_failure(
            &super::execution::raised(py, error),
            preparing,
        ))
    }

    /// `("request", *Failure fields)`: the shell raises `RequestRejected(Failure(...))`.
    pub(crate) fn request_refusal<'py>(
        py: Python<'py>,
        error: &RequestRejected,
    ) -> PyResult<Bound<'py, PyAny>> {
        let f = &*error.failure;
        (
            "request",
            &f.code,
            &f.category,
            &f.detail,
            &f.phase,
            &f.sqlstate,
            &f.cause,
        )
            .into_bound_py_any(py)
    }

    /// `("ok", CompiledTemplate)`, or the refusal the shell raises.
    fn compiled<'py>(
        py: Python<'py>,
        result: Result<std::sync::Arc<_query::CompiledQuery>, RequestRejected>,
    ) -> PyResult<Bound<'py, PyAny>> {
        match result {
            Ok(query) => ("ok", CompiledTemplate(query)).into_bound_py_any(py),
            Err(error) => request_refusal(py, &error),
        }
    }

    /// How many Python frames deeper than a script's top level the shell's `compile_query` runs,
    /// as CPython counts them against `sys.getrecursionlimit()` (D-capbound4-1): its frames on
    /// this thread less 2 (`<module>` and itself), plus 1000 less the limit. A limit above
    /// 1000 + that gives 0: a Rust bound cannot rise past 1000's (R-CPY R-apidepth-1).
    fn caller_frames(py: Python<'_>) -> PyResult<usize> {
        let sys = py.import("sys")?;
        let limit: i64 = sys.call_method0("getrecursionlimit")?.extract()?;
        let mut frames = 0_i64;
        // ValueError without a Python frame (a call from C alone): none.
        let mut frame = sys.call_method0("_getframe").ok();
        while let Some(current) = frame.filter(|frame| !frame.is_none()) {
            frames += 1;
            frame = Some(current.getattr("f_back")?);
        }
        Ok(usize::try_from(frames - 2 + 1000 - limit).unwrap_or(0))
    }

    /// `pietto.execution.compile_query` (route key `project.emit.bundle`) with the shell's
    /// `supported_compatibility` function: `("ok", template)`, `("request", *failure)` or
    /// `("compile", status, emission, text)`. A `str` with a lone surrogate keeps it, as the
    /// CLI's argv does.
    #[pyfunction]
    #[allow(clippy::too_many_arguments)] // compile_query's arguments, in its order
    fn compile_query<'py>(
        py: Python<'py>,
        project: &Bound<'py, PyAny>,
        module: &Bound<'py, PyAny>,
        kind: &Bound<'py, PyAny>,
        name: &Bound<'py, PyAny>,
        dialect: &Bound<'py, PyAny>,
        emission_contract: &Bound<'py, PyAny>,
        literal_policy: &Bound<'py, PyAny>,
        compatibility: &Bound<'py, PyAny>,
    ) -> PyResult<Bound<'py, PyAny>> {
        let checked = project_value(project)?;
        let named = [
            value(module)?,
            value(kind)?,
            value(name)?,
            value(dialect)?,
            value(emission_contract)?,
            value(literal_policy)?,
        ];
        let [
            module,
            kind,
            name,
            dialect,
            emission_contract,
            literal_policy,
        ] = &named;
        let arguments = [
            ("module", module),
            ("kind", kind),
            ("name", name),
            ("dialect", dialect),
            ("emission_contract", emission_contract),
            ("literal_policy", literal_policy),
        ];
        if let Err(refusal) = _query::_checked_arguments(&checked, &arguments) {
            return request_refusal(py, &refusal);
        }
        let project = match root(project, checked)? {
            Root::Path(project) => project,
            Root::Unpinned => return unpinned(py, dialect.text().unwrap_or_default()),
            Root::Raised(error) => return request_refusal(py, &request_failed(py, &error, false)),
        };
        let (compatibility, unsupported) = self::compatibility(compatibility)?;
        let frames = caller_frames(py)?;
        let result = py.detach(|| {
            on_command_stack(|| {
                _query::compile_query_at(
                    frames,
                    &project,
                    module,
                    kind,
                    name,
                    dialect,
                    emission_contract,
                    literal_policy,
                    &compatibility,
                )
            })
        });
        match result {
            // Python computes it while preparing the template, after a VERIFIED emission: a
            // DuckDB or SQLite template is made without it, a live one's build refuses where it
            // reads it (COMPILED_COMPATIBILITY, lead ruling R-W9-54).
            Ok(_) if unsupported.is_some() => request_refusal(
                py,
                &request_failed(py, &unsupported.expect("checked"), true),
            ),
            Err(_query::CompileQueryError::RequestRejected(error))
                if unsupported.is_some()
                    && error.failure.detail.as_deref() == Some("COMPILED_COMPATIBILITY") =>
            {
                request_refusal(
                    py,
                    &request_failed(py, &unsupported.expect("checked"), true),
                )
            }
            Ok(query) => compiled(py, Ok(query)),
            Err(_query::CompileQueryError::RequestRejected(error)) => request_refusal(py, &error),
            Err(_query::CompileQueryError::CompileRejected(error)) => (
                "compile",
                &error.status,
                PyBytes::new(py, &error.emission),
                &error.text,
            )
                .into_bound_py_any(py),
        }
    }

    /// `pietto.execution.export_bundle` of a query this extension compiled or loaded (the shell
    /// checks None and the type first): `("ok", payload, pin, producer, compatibility)` or
    /// `("request", *failure)`.
    #[pyfunction]
    fn export_bundle<'py>(
        py: Python<'py>,
        template: &Bound<'py, CompiledTemplate>,
    ) -> PyResult<Bound<'py, PyAny>> {
        let query = Value::Object(Instance::CompiledQuery(template.get().0.clone()));
        match py.detach(|| on_command_stack(|| _query::export_bundle(&query))) {
            Ok(bundle) => (
                "ok",
                PyBytes::new(py, &bundle.payload),
                &bundle.pin,
                &bundle.producer,
                &bundle.compatibility,
            )
                .into_bound_py_any(py),
            Err(error) => request_refusal(py, &error),
        }
    }

    /// `pietto.execution.load_bundle` (route key `project.emit.bundle`) with the shell's
    /// `supported_compatibility` function: `("ok", template)` or `("request", *failure)`.
    #[pyfunction]
    fn load_bundle<'py>(
        py: Python<'py>,
        payload: &Bound<'py, PyAny>,
        expected_pin: &Bound<'py, PyAny>,
        accepted_producer: &Bound<'py, PyAny>,
        accepted_compatibility: &Bound<'py, PyAny>,
        compatibility: &Bound<'py, PyAny>,
    ) -> PyResult<Bound<'py, PyAny>> {
        let payload = value(payload)?;
        let records = [
            value(expected_pin)?,
            value(accepted_producer)?,
            value(accepted_compatibility)?,
        ];
        let (compatibility, unsupported) = self::compatibility(compatibility)?;
        let [pin, producer, accepted] = &records;
        let result = py.detach(|| {
            on_command_stack(|| {
                _query::load_bundle(&payload, pin, producer, accepted, &compatibility)
            })
        });
        match (result, unsupported) {
            // Python computes it first thing accepting the bundle, past only the argument checks
            // (the PUBLIC_BUNDLE_* checks come after it): a bundle_failure.
            (Err(refusal), Some(_))
                if matches!(
                    refusal.failure.detail.as_deref(),
                    Some(
                        "PUBLIC_PAYLOAD_REQUIRED"
                            | "PUBLIC_PAYLOAD_TYPE"
                            | "PUBLIC_TRUST_INPUT_REQUIRED"
                            | "PUBLIC_TRUST_INPUT_TYPE"
                    )
                ) =>
            {
                request_refusal(py, &refusal)
            }
            (_, Some(error)) => request_refusal(
                py,
                &RequestRejected::new(_errors::bundle_failure(&super::execution::raised(
                    py, &error,
                ))),
            ),
            (result, None) => compiled(py, result),
        }
    }

    /// The native install's code identity (the shell's `semantic_build_identity()`), or None:
    /// the shell raises `CompiledError("COMPILED_CODE_ORIGIN")`. The build's digest while this
    /// extension, the implementation marker, every `.py` file of the pietto RECORD and the ANTLR
    /// runtime's hold their recorded bytes (R-W9-52), checked on every call; otherwise the digest
    /// of the installed code, as the pure build computes a new identity after a change (R-W9-53).
    /// `release` is the ANTLR runtime's, which the shell takes, as the pure identity does, from
    /// the one distribution on `sys.path` that owns the imported runtime.
    #[pyfunction]
    #[pyo3(pass_module)]
    fn code_identity(module: &Bound<'_, PyModule>, release: String) -> PyResult<Option<String>> {
        let file: std::path::PathBuf = module.getattr("__file__")?.extract()?;
        // The pure identity's `import antlr4`; a runtime without a file has no owner.
        let antlr = module.py().import("antlr4")?.getattr("__file__").ok();
        let Some(antlr) = antlr.and_then(|antlr| antlr.extract::<std::path::PathBuf>().ok()) else {
            return Ok(None);
        };
        Ok(module.py().detach(|| {
            pietto_execution::execution::_identity::native_identity(
                &file,
                &antlr,
                &release,
                super::CODE_IDENTITY,
            )
        }))
    }

    /// Private test hook: panics, so a test can see fd 2 stay clean (blueprint 2.5 witness).
    #[pyfunction]
    fn _panic_witness() {
        panic!("pietto-native panic witness");
    }
}

/// The Python ends of `serve_lsp`.
mod lsp {
    use pietto_lsp::_lsp::{_Inbox, Inbound};
    use pyo3::prelude::*;
    use pyo3::types::PyBytes;
    use std::cell::Cell;
    use std::io::{self, Write};
    use std::rc::Rc;
    use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
    use std::time::Duration;

    /// The reader's queue. While it waits, Python's signal handlers run (py: a blocking
    /// `queue.get` is interrupted): each `checks` request is answered on the caller's thread
    /// with what they raised; one that raises ends the session as end of input does (no
    /// output) and `serve_lsp` raises it.
    pub(crate) struct Inbox {
        pub(crate) receiver: Receiver<Inbound>,
        pub(crate) checks: Sender<Sender<PyResult<()>>>,
        pub(crate) interrupt: Rc<Cell<Option<PyErr>>>,
    }

    impl _Inbox for Inbox {
        fn get(&mut self) -> Inbound {
            loop {
                match self.receiver.recv_timeout(Duration::from_millis(100)) {
                    Ok(item) => return item,
                    // A reader that died without a sentinel is a framing error.
                    Err(RecvTimeoutError::Disconnected) => return Inbound::FramingError,
                    Err(RecvTimeoutError::Timeout) => {
                        let (reply, answer) = mpsc::channel();
                        // The caller's thread answers every request until `checks` drops.
                        let checked = self.checks.send(reply).map(|()| answer.recv());
                        if let Ok(Ok(Err(error))) = checked {
                            self.interrupt.set(Some(error));
                            return Inbound::Eof;
                        }
                    }
                }
            }
        }

        fn get_nowait(&mut self) -> Option<Inbound> {
            self.receiver.try_recv().ok()
        }
    }

    /// The `stdout` passed to `serve` (py: `_send`'s `write`, then `flush`).
    ///
    /// shortcut: any exception ends the session as closed output, where Python does so only for
    /// OSError and ValueError; upgrade if a caller passes a stream that raises others.
    pub(crate) struct Stream(pub(crate) Py<PyAny>);

    impl Write for Stream {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            Python::attach(|py| {
                let frame = PyBytes::new(py, buf);
                self.0
                    .bind(py)
                    .call_method1("write", (frame,))
                    .map(|_| buf.len())
            })
            .map_err(io::Error::other)
        }

        fn flush(&mut self) -> io::Result<()> {
            Python::attach(|py| self.0.bind(py).call_method0("flush").map(drop))
                .map_err(io::Error::other)
        }
    }

    /// `sys.stderr` as `_report` reaches it: looked up on each call and skipped when None; the
    /// server ignores a failure.
    pub(crate) struct Stderr;

    fn stderr_call(text: Option<&[u8]>) -> io::Result<()> {
        Python::attach(|py| {
            let stderr = py.import("sys")?.getattr("stderr")?;
            if stderr.is_none() {
                return Ok(());
            }
            match text {
                Some(text) => stderr.call_method1(
                    "write",
                    // shortcut: bytes that are not generalized UTF-8 go through lossily; the
                    // server writes only PyStr surrogatepass bytes, so none reach here.
                    (match pyvalue::PyStr::from_surrogatepass_bytes(text) {
                        Ok(text) => super::_native::py_text(py, &text)?,
                        Err(_) => pyo3::types::PyString::new(py, &String::from_utf8_lossy(text))
                            .into_any(),
                    },),
                ),
                None => stderr.call_method0("flush"),
            }
            .map(drop)
        })
        .map_err(io::Error::other)
    }

    impl Write for Stderr {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            stderr_call(Some(buf)).map(|()| buf.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            stderr_call(None)
        }
    }
}
