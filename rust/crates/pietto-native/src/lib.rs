//! `pietto._native`, the PyO3 shell and composition root (r19 2.2, blueprint 2.2 and 2.6):
//! the build-time route table and the panic policy. No Pietto logic lives here: each seam
//! assembles its context from the product crates, calls them and returns bytes that the
//! Python shell writes. A seam is reachable only through a route key routes.txt claims.
#![forbid(unsafe_code)]
#![recursion_limit = "1024"] // auto-trait checks walk deep, recursive type graphs

include!(concat!(env!("OUT_DIR"), "/routes.rs"));
include!(concat!(env!("OUT_DIR"), "/identity.rs"));

mod identity;
// `recorded_library` is the execution routes' driver check (R-W9-42), unused until a route loads
// a driver; exported, so that no allowance hides another unused item of the module.
pub use identity::recorded_library;

#[pyo3::pymodule]
mod _native {
    use pietto_cli_core::cli::on_command_stack;
    use pyo3::prelude::*;
    use pyo3::types::{PyBytes, PyInt, PyString};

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
        // The default hook writes a thread-numbered line to fd 2, past sys.stderr; PyO3 still
        // raises PanicException with the payload, so the hook only has to stay silent.
        std::panic::set_hook(Box::new(|_| {}));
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
    /// converting thread may hold, so no thread waits for the GIL while the GIL's holder waits
    /// for it.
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
            super::identity::native_identity(&file, &antlr, &release, super::CODE_IDENTITY)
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
