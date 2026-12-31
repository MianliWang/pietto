//! `pietto fetch` (Phase84) and `pietto package update` (T12): `cli_main`'s arms for
//! `ShellEnd::Fetch` and `ShellEnd::PackageUpdate`, the only file of the shell that names
//! pietto_fetch (crate graph rule 11).

use pietto_cli_core::cli::{Chunk, FetchRequest, UpdateRequest, on_command_stack};
use pyo3::exceptions::{PyOSError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::PyBytes;

pub(crate) fn run(py: Python<'_>, request: FetchRequest) -> PyResult<(i64, Vec<Chunk>)> {
    detached(py, move |interrupted, resolve| {
        pietto_fetch::run(&request, interrupted, resolve)
    })
}

/// `pietto package update`, interrupted as [`run`]: everything is as it was before the exception
/// propagates.
pub(crate) fn run_update(py: Python<'_>, request: UpdateRequest) -> PyResult<(i64, Vec<Chunk>)> {
    detached(py, move |interrupted, resolve| {
        pietto_fetch::run_update(&request, interrupted, resolve)
    })
}

/// Runs `command` detached on the command stack. Each call of its argument asks this thread,
/// Python's, to check signals, and is true after an exception from a signal handler (Ctrl-C's
/// `KeyboardInterrupt`), which is returned beside the result.
pub(crate) fn interruptible<T: Send>(
    py: Python<'_>,
    command: impl FnOnce(&dyn Fn() -> bool) -> T + Send,
) -> (T, Option<PyErr>) {
    py.detach(move || {
        let (checks, check_requests) = std::sync::mpsc::channel();
        std::thread::scope(|scope| {
            let walker = scope.spawn(move || {
                on_command_stack(move || {
                    let interrupt = std::cell::RefCell::new(None);
                    let interrupted = || {
                        let (reply, answer) = std::sync::mpsc::channel();
                        if checks.send(reply).is_err() {
                            return false;
                        }
                        match answer.recv() {
                            Ok(Err(error)) => {
                                interrupt.replace(Some(error));
                                true
                            }
                            _ => false,
                        }
                    };
                    let outcome = command(&interrupted);
                    (outcome, interrupt.take())
                })
            });
            // Ends once the command has dropped `checks` (it returned or panicked).
            for reply in check_requests {
                let _ = reply.send(Python::attach(|py| py.check_signals()));
            }
            walker
                .join()
                .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
        })
    })
}

/// Runs a request [`interruptible`], with the system resolver, and returns its exit code and
/// writes. The walk checks signals between packages, among the modules of a large one, between
/// location reads, at least once a second while a GET waits on the network, and before the lines
/// print (as `serve_lsp`'s server does); after an exception the run removes what it created and
/// the exception propagates uncaught, as for `pietto lsp`. A signal after the last check leaves
/// what the run did in place, and it raises once this returns, before `cli.py`'s `_main` replays
/// anything. So the run's own writes (what cleanup names, or the report) go to `sys.stderr` and
/// `sys.stdout` here, and only those that fail are returned for `_main`, which names the failure.
/// A signal that cuts a waiting write short raises from it: that is no failed write, and ends the
/// run with what the stream took. An interrupted run drops them: a failing write never replaces
/// the interrupt.
fn detached(
    py: Python<'_>,
    command: impl FnOnce(&dyn Fn() -> bool, &pietto_fetch::Resolve) -> (i64, Vec<Chunk>) + Send,
) -> PyResult<(i64, Vec<Chunk>)> {
    let ((code, chunks), interrupt) = interruptible(py, move |interrupted| {
        let resolve: pietto_fetch::Resolve = std::sync::Arc::new(pietto_fetch::system_resolve);
        command(interrupted, &resolve)
    });
    let sys = py.import("sys")?;
    let mut failed = Vec::new();
    for chunk in chunks {
        let (name, data) = match &chunk {
            Chunk::Text(data) | Chunk::Bytes(data, _) => ("stdout", data),
            Chunk::Stderr(data) => ("stderr", data),
            Chunk::Lineage(_) => {
                return Err(pyo3::exceptions::PyRuntimeError::new_err(
                    "unexpected lineage output in fetch",
                ));
            }
        };
        let text = PyBytes::new(py, data).call_method1("decode", ("utf-8", "surrogatepass"))?;
        let stream = sys.getattr(name)?;
        // The first failure ends the writes, as in `_main`.
        if failed.is_empty() && !stream.is_none() {
            match stream.call_method1("write", (text,)) {
                Ok(_) => continue,
                // What `_main` takes for a failed write.
                Err(error)
                    if error.is_instance_of::<PyOSError>(py)
                        || error.is_instance_of::<PyValueError>(py) => {}
                Err(error) => return Err(interrupt.unwrap_or(error)),
            }
        }
        failed.push(chunk);
    }
    interrupt.map_or(Ok((code, failed)), Err)
}
