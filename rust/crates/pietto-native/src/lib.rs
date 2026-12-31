//! `pietto._native`, the PyO3 shell and composition root (r19 2.2, blueprint 2.2 and 2.6):
//! the panic policy. No Pietto logic lives here: each seam assembles its context from the
//! product crates, calls them and returns bytes that the Python glue writes (L5: there is no
//! Python implementation and no route table; routes.txt retired, lead ruling R-L5-2).
// Blueprint 2.4: the only unsafe code is the Arrow PyCapsule import in `arrow_ffi`, each block
// allowed and explained; anything else is still refused.
#![deny(unsafe_code)]
#![recursion_limit = "1024"] // auto-trait checks walk deep, recursive type graphs

include!(concat!(env!("OUT_DIR"), "/identity.rs"));

mod arrow_ffi;
mod contract;
mod execution;
mod fetch;
mod import;
mod interop;
#[cfg(unix)] // pietto.execution's job store imports fcntl
mod saved;
#[cfg(unix)] // pietto.execution's job store imports fcntl
mod saved_read;
mod workspace;

pyo3::create_exception!(
    pietto._project.project_compiled_schema,
    CompiledError,
    pyo3::exceptions::PyValueError,
    "A value-free category; no bundle or parameter content enters diagnostics."
);

#[pyo3::pymodule]
mod _native {
    use pietto_cli_core::cli::on_command_stack;
    use pietto_emit::_project::project_sql_emission_cli::ProjectSession;
    use pyo3::prelude::*;
    use pyo3::types::{PyBytes, PyInt, PyMapping, PyString};

    /// pietto.execution's execute and its result objects (lead ruling R-W9-30).
    #[pymodule_export]
    use super::execution::{
        _result_batch, CompiledChecks, ResultBatch, ResultHandle, check, execute,
    };

    /// pietto.interop's seven functions (api.interop, PL.138 (2)).
    #[pymodule_export]
    use super::interop::{
        plot_line, plot_scatter, to_numpy, to_pandas, to_polars, to_scipy_coo, to_scipy_csr,
    };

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
        let _ = pietto_execution::execution::_duckdb::PYARROW_CHECK.set(super::execution::pyarrow);
        // The ADBC route's driver library is found the same way (R-W9-40).
        let _ = pietto_exec::_project::project_execution_postgres_adbc_native::DRIVER_LIBRARY
            .set(super::execution::adbc_driver_library);
        Ok(())
    }

    /// An explicit project session owns syntax, bounded analyses and verified plans.
    /// No Python object, file handle, emitted SQL or execution result is retained.
    #[pyclass(frozen, module = "pietto._native")]
    struct _ModuleParses {
        state: std::sync::Mutex<ProjectSession>,
    }

    // Concurrent calls can compile independently. An unavailable cache
    // costs a fresh compilation and cannot affect the document.
    fn session(
        parses: Option<&_ModuleParses>,
    ) -> Option<std::sync::MutexGuard<'_, ProjectSession>> {
        parses.and_then(|p| p.state.try_lock().ok())
    }

    #[pymethods]
    impl _ModuleParses {
        #[new]
        fn new() -> Self {
            Self {
                state: std::sync::Mutex::default(),
            }
        }
    }

    /// The streaming shell keeps the validated arguments fixed. No incoming
    /// line can provide a path, a selector or an option.
    #[pyclass(frozen, module = "pietto._native")]
    struct _EmissionSession {
        arguments: Vec<pyvalue::PyStr>,
        columns: i64,
        state: _ModuleParses,
    }

    #[pymethods]
    impl _EmissionSession {
        fn compile<'py>(
            &self,
            py: Python<'py>,
            line: &[u8],
        ) -> PyResult<Option<Bound<'py, PyBytes>>> {
            if line != b"compile\n" && line != b"compile\r\n" {
                return Ok(None);
            }
            let info = py.version_info();
            let python = pietto_argparse::Version(info.major, info.minor, info.patch);
            let result = py.detach(|| {
                on_command_stack(|| {
                    pietto_emit::_project::project_sql_emission_cli::run_project_emit_sql_reading(
                        &self.arguments,
                        self.columns,
                        python,
                        session(Some(&self.state)).as_deref_mut(),
                        None,
                        &mut || None,
                    )
                })
            }).map_err(|error| {
                pyo3::exceptions::PyUnicodeEncodeError::new_err(("utf-8", "", 0, 0, error.message))
            })?;
            Ok(Some(PyBytes::new(py, &result.stdout)))
        }
    }

    /// Seam S-C2 (`project.emit.<dialect>`, `api.compiler`): `run_project_emit_sql` of
    /// `_project/project_sql_emission_cli.py` as `(exit_code, stdout, stderr, written)`, with
    /// the shell's `shutil.get_terminal_size().columns`; argparse text follows this interpreter's
    /// `sys.version_info` (lead ruling R-W9-45). Arguments and stderr are `PyStr`s, so a lone
    /// surrogate (a file name that is not UTF-8) is kept; a JSON document that would hold one
    /// raises `UnicodeEncodeError`, as Python's `canonical` does. `request` is what `--request -`
    /// reads.
    #[pyfunction]
    #[pyo3(signature = (arguments, columns, request=None, parses=None))]
    fn run_project_emit_sql<'py>(
        py: Python<'py>,
        arguments: Vec<Bound<'py, PyString>>,
        #[pyo3(from_py_with = terminal_width)] columns: i64,
        request: Option<Vec<u8>>,
        parses: Option<&_ModuleParses>,
    ) -> PyResult<(i64, Bound<'py, PyBytes>, Bound<'py, PyAny>, bool)> {
        let info = py.version_info();
        let python = pietto_argparse::Version(info.major, info.minor, info.patch);
        let arguments = arguments.iter().map(py_str).collect::<PyResult<Vec<_>>>()?;
        let result = py.detach(move || {
            on_command_stack(move || {
                pietto_emit::_project::project_sql_emission_cli::run_project_emit_sql_reading(
                    &arguments,
                    columns,
                    python,
                    session(parses).as_deref_mut(),
                    None,
                    &mut || request.clone(),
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
            "emit-sql-json" => |path, dialect, output, mode, settings| {
                cli::_run_emit_sql_json(path, dialect, output, mode, settings, None, "v2")
            },
            "emit-sql" => |path, dialect, output, mode, settings| {
                cli::_run_emit_sql(path, dialect, output, mode, settings, None, "v2")
            },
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
    /// `(exit_code, stdout, stderr)`: `seam` is `project-check` or `project-relation-columns`
    /// (keys `project.check.check`, and `project.check.relation-columns`, which is also what
    /// `project.emit.explain` writes; `output_format` is text or json), `project-fmt`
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
            "project-check" => |path, format, _, _| cli::_run_project_check(path, format, &[]),
            "project-relation-columns" => {
                |path, format, _, _| cli::_run_project_relation_columns(path, format, &[])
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

    /// `cli_main`'s writes in order: (0 text, 1 bytes with a failure note, 2 stderr; data; note).
    type Writes<'py> = Vec<(u8, Bound<'py, PyBytes>, Option<String>)>;

    /// `cli.py`'s `_main(arguments)` (L5: the Python implementation retired) with the shell's
    /// `shutil.get_terminal_size().columns`, package version (None: the source tree's fallback)
    /// and this interpreter's argparse
    /// text (R-W9-45). Returns `(end, chunks)`: `end` is the exit code, `None` for `pietto lsp`
    /// (the shell serves it on its own streams) or a `str`, the note of `main`'s
    /// `_StdoutWriteError`; `chunks` are the writes in order, each `(kind, data, note)`: kind 0
    /// stdout text, 1 stdout bytes (Python writes them to `sys.stdout.buffer`; `note`, if any,
    /// is what a failed write or flush reports), 2 stderr text. Text is UTF-8 with lone
    /// surrogates kept (`surrogatepass`).
    #[pyfunction]
    fn cli_main<'py>(
        py: Python<'py>,
        arguments: Vec<Bound<'py, PyString>>,
        #[pyo3(from_py_with = terminal_width)] columns: i64,
        version: Option<String>,
    ) -> PyResult<(Bound<'py, PyAny>, Writes<'py>)> {
        use pietto_cli_core::cli::{self, Chunk, ShellEnd};
        let info = py.version_info();
        let mut shell = cli::Shell {
            columns,
            version: version.unwrap_or_else(|| cli::_FALLBACK_VERSION.to_owned()),
            python: pietto_argparse::Version(info.major, info.minor, info.patch),
            schemas: Vec::new(),
            compared: None,
            input: None,
        };
        let arguments = arguments.iter().map(py_str).collect::<PyResult<Vec<_>>>()?;
        let (mut end, mut chunks) = py.detach(|| {
            on_command_stack(|| match cli::run_in_shell(&arguments, shell.clone()) {
                (ShellEnd::Contract(files), _) => {
                    shell.schemas = crate::contract::schemas(files);
                    cli::run_in_shell(&arguments, shell.clone())
                }
                done => done,
            })
        });
        if end == ShellEnd::Input {
            shell.input = Some(standard_input(py)?);
            (end, chunks) = py.detach(|| on_command_stack(|| cli::run_in_shell(&arguments, shell)));
        } else if let ShellEnd::ImportCompare(request) = end {
            let (compared, interrupt) = crate::fetch::interruptible(py, |interrupted| {
                crate::import::compared(request, interrupted)
            });
            if let Some(error) = interrupt {
                return Err(error);
            }
            shell.compared = Some(compared);
            (end, chunks) = py.detach(|| on_command_stack(|| cli::run_in_shell(&arguments, shell)));
        }
        let end = match end {
            ShellEnd::Exit(code) => code.into_bound_py_any(py)?,
            ShellEnd::Lsp => py.None().into_bound(py),
            ShellEnd::ProjectSession(arguments) => Bound::new(
                py,
                _EmissionSession {
                    arguments,
                    columns,
                    state: _ModuleParses::new(),
                },
            )?
            .into_any(),
            ShellEnd::Note(note) => note.into_bound_py_any(py)?,
            ShellEnd::Fetch(request) => {
                let (code, written) = crate::fetch::run(py, request)?;
                chunks.extend(written);
                code.into_bound_py_any(py)?
            }
            ShellEnd::PackageUpdate(request) => {
                let (code, written) = crate::fetch::run_update(py, request)?;
                chunks.extend(written);
                code.into_bound_py_any(py)?
            }
            // The second run has what the first asked for.
            ShellEnd::Contract(_) | ShellEnd::ImportCompare(_) | ShellEnd::Input => {
                2.into_bound_py_any(py)?
            }
        };
        let chunks = chunks
            .into_iter()
            .map(|chunk| {
                Ok(match chunk {
                    Chunk::Text(data) => (0, PyBytes::new(py, &data), None),
                    Chunk::Bytes(data, note) => (1, PyBytes::new(py, &data), note),
                    Chunk::Stderr(data) => (2, PyBytes::new(py, &data), None),
                    Chunk::Lineage(json) => {
                        let size = py.detach(|| json.byte_len())?;
                        let bytes = PyBytes::new_with(py, size, |buffer| {
                            py.detach(|| json.write_to(buffer))?;
                            Ok(())
                        })?;
                        (1, bytes, None)
                    }
                })
            })
            .collect::<PyResult<_>>()?;
        Ok((end, chunks))
    }

    /// What `sys.stdin` holds, at most one byte more than a request may; None where it cannot be
    /// read. Python reads it, so that an interrupt ends the wait.
    fn standard_input(py: Python<'_>) -> PyResult<Option<Vec<u8>>> {
        use pietto_emit::_project::project_sql_emission_contract::MAX_INPUT_BYTES;
        let read = py
            .import("sys")
            .and_then(|sys| sys.getattr("stdin")?.getattr("buffer"))
            .and_then(|input| input.call_method1("read", (MAX_INPUT_BYTES + 1,)))
            .and_then(|data| data.extract::<Vec<u8>>());
        match read {
            Err(error) if !error.is_instance_of::<pyo3::exceptions::PyException>(py) => Err(error),
            read => Ok(read.ok()),
        }
    }

    /// One diagnostic of `parse_source`: code, severity value, message, then the location's
    /// path, line, column, end line and end column, then the suggestion.
    type ParseDiagnostic<'py> = (
        String,
        &'static str,
        Bound<'py, PyAny>,
        Option<Bound<'py, PyAny>>,
        i64,
        i64,
        Option<i64>,
        Option<i64>,
        Option<Bound<'py, PyAny>>,
    );

    /// `pietto.parser_api.parse_source(source, path=path)`'s diagnostics, in order, as tuples
    /// the glue makes its 0.2.3 records from (R-L5-2); `path` is `source_path`'s `str(path)`.
    /// Lone surrogates are kept, in the source and in the path.
    #[pyfunction]
    fn parse_source<'py>(
        py: Python<'py>,
        source: Bound<'py, PyString>,
        path: Option<Bound<'py, PyString>>,
    ) -> PyResult<Vec<ParseDiagnostic<'py>>> {
        use pietto_syntax::parser_api::parse_source_diagnostics;
        let source = py_str(&source)?;
        let path = path.map(|text| py_str(&text)).transpose()?;
        let diagnostics = detached(py, move || {
            parse_source_diagnostics(
                &source,
                path.as_ref().map(pietto_diag::errors::StrOrPath::Str),
            )
        })
        .ok_or_else(|| {
            pyo3::exceptions::PyValueError::new_err(
                "a source with lone surrogates that holds nearly every private-use character \
                 is not supported",
            )
        })?;
        diagnostics
            .iter()
            .map(|d| {
                let text = |text: &pyvalue::PyStr| py_text(py, text);
                let location = &d.location;
                Ok((
                    d.code.clone(),
                    d.severity.value(),
                    text(&d.message)?,
                    location.path.as_ref().map(text).transpose()?,
                    location.line,
                    location.column,
                    location.end_line,
                    location.end_column,
                    d.suggestion.as_ref().map(text).transpose()?,
                ))
            })
            .collect()
    }

    /// `api.lsp`: `_lsp.serve(stdin, stdout, version=version)`. With `stdin` and the shell's
    /// `reader` (R-L5-4), `stdin.fileno()` is read as Python reads it, whatever the descriptor
    /// (`lsp::Feed`); without them (the L2-L4 shell, which calls only for a stdin that reads
    /// descriptor 0) a thread reads descriptor 0 itself. Each frame goes through `stdout`'s own
    /// `write` and `flush`; a frame that the output refused may stay in its buffer, and the shell's
    /// last flush then says why. `_report` writes through `sys.stderr`. Returns the exit code, or
    /// raises what `stdin.fileno()` or the reader's start raised, what a signal handler raised while
    /// the session waited for input, or what `stdout` raised other than OSError and ValueError when
    /// no handler survived it.
    ///
    /// The server runs on the command stack (R-W9-44: a deep document must not exhaust a small
    /// caller stack); the caller's thread only answers its signal checks, as Python runs signal
    /// handlers on the main thread alone.
    #[pyfunction]
    #[pyo3(signature = (stdout, version, stdin=None, reader=None))]
    fn serve_lsp(
        py: Python<'_>,
        stdout: Py<PyAny>,
        version: Option<String>,
        stdin: Option<Bound<'_, PyAny>>,
        reader: Option<Bound<'_, PyAny>>,
    ) -> PyResult<i64> {
        use super::lsp;
        // None (L5): the source tree's fallback, as `cli_main`.
        let version = version.unwrap_or_else(|| pietto_cli_core::cli::_FALLBACK_VERSION.to_owned());
        let (sender, receiver) = std::sync::mpsc::channel();
        let put = move |item| {
            let _ = sender.send(item);
        };
        if let (Some(stdin), Some(reader)) = (stdin, reader) {
            lsp::Feed::start(&stdin.call_method0("fileno")?, &reader, put)?;
        } else {
            // Left blocked at exit, as Python's daemon reader.
            std::thread::spawn(move || pietto_lsp::_lsp::_read_frames(std::io::stdin(), put));
        }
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
                        let code = server.run();
                        let raised = server.raised.take().and_then(lsp::raised);
                        (code, interrupt.take().or(raised))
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

    /// The `constants` of a compile call: none, or a mapping of names to the text of their values;
    /// None for any other value.
    fn constant_values(
        constants: &Bound<'_, PyAny>,
    ) -> PyResult<Option<Vec<(pyvalue::PyStr, pyvalue::PyStr)>>> {
        if constants.is_none() {
            return Ok(Some(Vec::new()));
        }
        let Ok(constants) = constants.cast::<PyMapping>() else {
            return Ok(None);
        };
        let mut found = Vec::new();
        for item in constants.items()?.iter() {
            let (name, value): (Bound<'_, PyAny>, Bound<'_, PyAny>) = item.extract()?;
            let (Ok(name), Ok(value)) = (name.cast::<PyString>(), value.cast::<PyString>()) else {
                return Ok(None);
            };
            found.push((py_str(name)?, py_str(value)?));
        }
        Ok(Some(found))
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

    /// The shell's `supported_compatibility()`, computed here (R-L5-8): its values, or the
    /// Exception it raised with no values (which no template's compatibility equals). Python
    /// computes it after the argument checks, inside a refusal's `try`; each seam replays the
    /// exception at that point.
    pub(crate) fn compatibility(py: Python<'_>) -> PyResult<(Vec<CompiledValue>, Option<PyErr>)> {
        match supported_compatibility(&py.import("pietto._native")?) {
            Ok(values) => Ok((supported(values.extract()?)?, None)),
            Err(error) if error.is_instance_of::<PyException>(py) => Ok((Vec::new(), Some(error))),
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

    /// `("request", Failure)`: the shell raises `RequestRejected(Failure)`.
    pub(crate) fn request_refusal<'py>(
        py: Python<'py>,
        error: &RequestRejected,
    ) -> PyResult<Bound<'py, PyAny>> {
        let failure = super::execution::py_failure(py, &error.failure)?;
        ("request", failure).into_bound_py_any(py)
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

    /// `pietto.execution.compile_query` (route key `project.emit.bundle`): `("ok", template)`,
    /// `("request", Failure)` or
    /// `("compile", status, emission, text)`. A `str` with a lone surrogate keeps it, as the
    /// CLI's argv does.
    #[pyfunction]
    #[pyo3(signature = (project, module, kind, name, dialect, emission_contract, literal_policy, rewrite_rules, constants, parses=None))]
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
        rewrite_rules: &Bound<'py, PyAny>,
        constants: &Bound<'py, PyAny>,
        parses: Option<&_ModuleParses>,
    ) -> PyResult<Bound<'py, PyAny>> {
        let checked = project_value(project)?;
        let named = [
            value(module)?,
            value(kind)?,
            value(name)?,
            value(dialect)?,
            value(emission_contract)?,
            value(literal_policy)?,
            value(rewrite_rules)?,
        ];
        let [
            module,
            kind,
            name,
            dialect,
            emission_contract,
            literal_policy,
            rewrite_rules,
        ] = &named;
        let arguments = [
            ("module", module),
            ("kind", kind),
            ("name", name),
            ("dialect", dialect),
            ("emission_contract", emission_contract),
            ("literal_policy", literal_policy),
            ("rewrite_rules", rewrite_rules),
        ];
        if let Err(refusal) = _query::_checked_arguments(&checked, &arguments) {
            return request_refusal(py, &refusal);
        }
        let Some(constants) = constant_values(constants)? else {
            return request_refusal(py, &_query::argument_type());
        };
        let project = match root(project, checked)? {
            Root::Path(project) => project,
            Root::Unpinned => return unpinned(py, dialect.text().unwrap_or_default()),
            Root::Raised(error) => return request_refusal(py, &request_failed(py, &error, false)),
        };
        let (compatibility, unsupported) = self::compatibility(py)?;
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
                    rewrite_rules,
                    &constants,
                    &compatibility,
                    session(parses).as_deref_mut(),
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
                    && error.failure.detail.as_deref() == Some("code_identity_mismatch") =>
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

    /// `pietto.execution.compile_checks`: `("ok", checks)` or a refusal as [`compile_query`]'s.
    #[pyfunction]
    #[pyo3(signature = (project, module, name, dialect, emission_contract, constants, parses=None))]
    #[allow(clippy::too_many_arguments)] // compile_checks' arguments, in its order
    fn compile_checks<'py>(
        py: Python<'py>,
        project: &Bound<'py, PyAny>,
        module: &Bound<'py, PyAny>,
        name: &Bound<'py, PyAny>,
        dialect: &Bound<'py, PyAny>,
        emission_contract: &Bound<'py, PyAny>,
        constants: &Bound<'py, PyAny>,
        parses: Option<&_ModuleParses>,
    ) -> PyResult<Bound<'py, PyAny>> {
        let checked = project_value(project)?;
        let (module, name) = (value(module)?, value(name)?);
        let (dialect, contract) = (value(dialect)?, value(emission_contract)?);
        let given = [("module", &module), ("name", &name)];
        let mut arguments: Vec<_> = (given.into_iter())
            .filter(|(_, value)| **value != Value::None)
            .collect();
        arguments.extend([("dialect", &dialect), ("emission_contract", &contract)]);
        if let Err(refusal) = _query::_checked_arguments(&checked, &arguments) {
            return request_refusal(py, &refusal);
        }
        let Some(constants) = constant_values(constants)? else {
            return request_refusal(py, &_query::argument_type());
        };
        let project = match root(project, checked)? {
            Root::Path(project) => project,
            Root::Unpinned => return unpinned(py, dialect.text().unwrap_or_default()),
            Root::Raised(error) => return request_refusal(py, &request_failed(py, &error, false)),
        };
        let (compatibility, unsupported) = self::compatibility(py)?;
        let frames = caller_frames(py)?;
        let found = py.detach(|| {
            on_command_stack(|| {
                pietto_execution::execution::_check::compile_checks(
                    frames,
                    &project,
                    &module,
                    &name,
                    &dialect,
                    &contract,
                    &constants,
                    &compatibility,
                    session(parses).as_deref_mut(),
                )
            })
        });
        match (found, unsupported) {
            (Err(_query::CompileQueryError::CompileRejected(error)), _) => (
                "compile",
                &error.status,
                PyBytes::new(py, &error.emission),
                &error.text,
            )
                .into_bound_py_any(py),
            (_, Some(raised)) => request_refusal(py, &request_failed(py, &raised, true)),
            (Err(_query::CompileQueryError::RequestRejected(error)), None) => {
                request_refusal(py, &error)
            }
            (Ok(checks), None) => ("ok", CompiledChecks(checks)).into_bound_py_any(py),
        }
    }

    /// `pietto.execution.export_bundle` of a query this extension compiled or loaded (the shell
    /// checks None and the type first): `("ok", payload, pin, producer, compatibility)` or
    /// `("request", Failure)`.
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

    /// `pietto.execution.load_bundle` (route key `project.emit.bundle`): `("ok", template)` or
    /// `("request", Failure)`.
    #[pyfunction]
    fn load_bundle<'py>(
        py: Python<'py>,
        payload: &Bound<'py, PyAny>,
        expected_pin: &Bound<'py, PyAny>,
        accepted_producer: &Bound<'py, PyAny>,
        accepted_compatibility: &Bound<'py, PyAny>,
    ) -> PyResult<Bound<'py, PyAny>> {
        let payload = value(payload)?;
        let records = [
            value(expected_pin)?,
            value(accepted_producer)?,
            value(accepted_compatibility)?,
        ];
        let (compatibility, unsupported) = self::compatibility(py)?;
        let [pin, producer, accepted] = &records;
        let result = py.detach(|| {
            on_command_stack(|| {
                _query::load_bundle(&payload, pin, producer, accepted, &compatibility)
            })
        });
        match (result, unsupported) {
            // Python computes it first thing accepting the bundle, past only the argument checks
            // (the bundle_* checks come after it): a bundle_failure.
            (Err(refusal), Some(_))
                if matches!(
                    refusal.failure.detail.as_deref(),
                    Some(
                        "payload_missing"
                            | "payload_type_mismatch"
                            | "trust_input_missing"
                            | "trust_input_type_mismatch"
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
    /// extension, the implementation marker and every `.py` file of the pietto RECORD hold their
    /// recorded bytes (R-W9-52), checked on every call; otherwise the digest of the installed
    /// code, as the pure build computes a new identity after a change (R-W9-53). The shell ships
    /// no ANTLR runtime (lead ruling R-L5-8): it is neither checked nor hashed.
    #[pyfunction]
    #[pyo3(pass_module)]
    fn code_identity(module: &Bound<'_, PyModule>) -> PyResult<Option<String>> {
        let file: std::path::PathBuf = module.getattr("__file__")?.extract()?;
        Ok(module.py().detach(|| {
            pietto_execution::execution::_identity::native_identity_alone(
                &file,
                super::CODE_IDENTITY,
            )
        }))
    }

    /// The shell's `supported_compatibility()` after L5 (R-L5-8): the compiled schema's
    /// `VERSIONS` and this install's code identity, or `CompiledError("COMPILED_CODE_ORIGIN")`
    /// (module `pietto._project.project_compiled_schema`, as 0.2.3 raises it), as the pure
    /// `semantic_build_identity()` refuses.
    #[pyfunction]
    #[pyo3(pass_module)]
    fn supported_compatibility<'py>(
        module: &Bound<'py, PyModule>,
    ) -> PyResult<Bound<'py, pyo3::types::PyTuple>> {
        let py = module.py();
        let identity = code_identity(module)?
            .ok_or_else(|| super::CompiledError::new_err("COMPILED_CODE_ORIGIN"))?;
        let mut values = pietto_project_base::_project::project_compiled_schema::VERSIONS
            .iter()
            .map(|version| version.into_bound_py_any(py))
            .collect::<PyResult<Vec<_>>>()?;
        values.push(identity.into_bound_py_any(py)?);
        pyo3::types::PyTuple::new(py, values)
    }

    /// A fresh Python copy of the vocabulary used by native execution failures.
    #[pyfunction]
    fn _execution_error_codes(py: Python<'_>) -> PyResult<Bound<'_, pyo3::types::PyDict>> {
        let codes = pyo3::types::PyDict::new(py);
        for &(code, entry) in pietto_execution::execution::_errors::CODES {
            codes.set_item(code, (entry[0], entry[1]))?;
        }
        Ok(codes)
    }

    /// The registry of the public detail words: word to its PIE-B codes, PIE-R codes, PIE-M
    /// codes, reports and parameter names.
    #[pyfunction]
    fn _detail_words(py: Python<'_>) -> PyResult<Bound<'_, pyo3::types::PyDict>> {
        let words = pyo3::types::PyDict::new(py);
        for entry in pietto_diag::details::WORDS {
            words.set_item(
                entry.word,
                (
                    entry.compile,
                    entry.run,
                    entry.import,
                    entry.reports,
                    entry.params,
                ),
            )?;
        }
        Ok(words)
    }

    /// A failure's `relation`, `field`, `key_fields`, `count`, `found_type`, `expected_type`,
    /// `function` and `rule`.
    type Place = (
        Option<(String, String)>,
        Option<String>,
        Option<Vec<String>>,
        Option<i64>,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
    );

    /// `str()` of the package's `Failure`: the code, its category and the explanation for its
    /// detail, then the context; `KeyError` for a code that is not a PIE-R code.
    #[pyfunction]
    #[allow(clippy::too_many_arguments)] // the fields of `Failure`
    fn _execution_failure_text(
        code: String,
        category: String,
        detail: Option<String>,
        phase: Option<String>,
        sqlstate: Option<String>,
        cause: Option<String>,
        place: Place,
        explanation: Option<String>,
    ) -> PyResult<String> {
        use pietto_exec::_project::project_premise_verification::{
            FailedPremise, PremiseSubject, RefusedView,
        };
        let missing = code.clone();
        let (relation, field, key, count, found, expected, function, rule) = place;
        let premise = relation.map(|(namespace, name)| {
            let subject = match (field.clone(), key) {
                (Some(field), _) => PremiseSubject::Field(field),
                (None, Some(key)) => PremiseSubject::Key(key),
                (None, None) => PremiseSubject::Relation,
            };
            std::sync::Arc::new(FailedPremise {
                count,
                types: found.map(|found| (found, expected)),
                view: function.is_some().then(|| {
                    Box::new(RefusedView {
                        function,
                        explanation: None,
                    })
                }),
                ..FailedPremise::new(&namespace, &name, subject)
            })
        });
        pietto_execution::execution::_errors::Failure {
            code,
            category,
            detail,
            phase,
            sqlstate,
            cause,
            premise,
            column: field,
            rule: rule.map(|rule| (rule, String::new())),
            explanation,
        }
        .__str__()
        .ok_or_else(|| pyo3::exceptions::PyKeyError::new_err(missing))
    }

    /// Private test hook: panics, so a test can see fd 2 stay clean (blueprint 2.5 witness).
    #[pyfunction]
    fn _panic_witness() {
        panic!("pietto-native panic witness");
    }
}

/// The Python ends of `serve_lsp`.
mod lsp {
    use pietto_lsp::_lsp::{_Inbox, _Raised, Inbound};
    use pyo3::exceptions::{PyException, PyOSError, PyValueError};
    use pyo3::prelude::*;
    use pyo3::types::{PyBytes, PyDict};
    use std::cell::Cell;
    use std::io::{self, Read, Write};
    use std::rc::Rc;
    use std::sync::Mutex;
    use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
    use std::time::Duration;

    /// py `serve`'s reader thread over any descriptor (R-L5-4): the shell's `reader(descriptor,
    /// size, put)` runs on a Python daemon thread and calls `os.read(descriptor, size())` until
    /// `size()` is 0, handing each result to `put`, or None for the exception that ends py's
    /// `_read_frames`; `_read_frames` frames them on a Rust thread. Neither call releases the
    /// GIL, so the reader waits on Python only inside `os.read`: CPython 3.12 and 3.13 end a
    /// thread that wakes there while the interpreter exits by unwinding its stack, which a Rust
    /// frame on it would turn into an abort.
    #[pyclass(frozen, module = "pietto._native")]
    pub(crate) struct Feed {
        sizes: Mutex<Receiver<usize>>,
        chunks: Sender<Option<Vec<u8>>>,
    }

    #[pymethods]
    impl Feed {
        /// How many bytes the framing reads next; 0 once it has stopped.
        fn size(&self) -> usize {
            self.sizes
                .lock()
                .map_or(0, |sizes| sizes.recv().unwrap_or(0))
        }

        fn put(&self, chunk: Option<&[u8]>) {
            let _ = self.chunks.send(chunk.map(<[u8]>::to_vec));
        }
    }

    impl Feed {
        /// py `threading.Thread(target=_read_frames, args=(stdin.fileno(), inbox),
        /// daemon=True).start()`, with the shell's `reader` as the target.
        pub(crate) fn start(
            descriptor: &Bound<'_, PyAny>,
            reader: &Bound<'_, PyAny>,
            put: impl FnMut(Inbound) + Send + 'static,
        ) -> PyResult<()> {
            let py = reader.py();
            let (size, sizes) = mpsc::channel();
            let (chunk, chunks) = mpsc::channel();
            // First: the reader's first `size` waits for it while holding the GIL. Left waiting
            // at exit, as the reader it serves; it ends once `feed` is dropped.
            std::thread::spawn(move || pietto_lsp::_lsp::_read_frames(Fed { size, chunks }, put));
            let feed = Feed {
                sizes: Mutex::new(sizes),
                chunks: chunk,
            };
            let feed = Bound::new(py, feed)?;
            let options = PyDict::new(py);
            options.set_item("target", reader)?;
            options.set_item(
                "args",
                (descriptor, feed.getattr("size")?, feed.getattr("put")?),
            )?;
            options.set_item("daemon", true)?;
            py.import("threading")?
                .getattr("Thread")?
                .call((), Some(&options))?
                .call_method0("start")?;
            Ok(())
        }
    }

    /// py `os.read(stdin, n)` in `_read_messages`: what the shell's reader read for `n`.
    struct Fed {
        size: Sender<usize>,
        chunks: Receiver<Option<Vec<u8>>>,
    }

    impl Read for Fed {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            let chunk = self
                .size
                .send(buf.len())
                .ok()
                .and_then(|()| self.chunks.recv().ok().flatten())
                .ok_or_else(|| io::Error::other("the reader's os.read raised"))?;
            let read = chunk.len().min(buf.len());
            buf[..read].copy_from_slice(&chunk[..read]);
            Ok(read)
        }
    }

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

    /// The `stdout` passed to `serve` (py: `_send`'s `write`, then `flush`): an OSError or
    /// ValueError is closed output; any other exception is a `_Raised`.
    pub(crate) struct Stream(pub(crate) Py<PyAny>);

    impl Write for Stream {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            Python::attach(|py| {
                let frame = PyBytes::new(py, buf);
                self.0
                    .bind(py)
                    .call_method1("write", (frame,))
                    .map(|_| buf.len())
                    .map_err(|error| output_error(py, error))
            })
        }

        fn flush(&mut self) -> io::Result<()> {
            Python::attach(|py| {
                self.0
                    .bind(py)
                    .call_method0("flush")
                    .map(drop)
                    .map_err(|error| output_error(py, error))
            })
        }
    }

    /// py `_send`'s `except (OSError, ValueError)`: closed output; any other exception is a
    /// `_Raised`.
    fn output_error(py: Python<'_>, error: PyErr) -> io::Error {
        if error.is_instance_of::<PyOSError>(py) || error.is_instance_of::<PyValueError>(py) {
            return io::Error::other(error);
        }
        let exception = error.is_instance_of::<PyException>(py);
        io::Error::other(_Raised {
            error: Box::new(error),
            exception,
        })
    }

    /// The exception a `_Raised` holds.
    pub(crate) fn raised(error: io::Error) -> Option<PyErr> {
        let raised = error.into_inner()?.downcast::<_Raised>().ok()?;
        raised.error.downcast::<PyErr>().ok().map(|error| *error)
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
