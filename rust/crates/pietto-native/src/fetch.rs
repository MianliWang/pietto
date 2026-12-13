//! `pietto fetch` (Phase84): `cli_main`'s arm for `ShellEnd::Fetch`, the only file of the shell
//! that names pietto_fetch (crate graph rule 11).

use pietto_cli_core::cli::{Chunk, FetchRequest, on_command_stack};
use pyo3::prelude::*;
use pyo3::types::PyBytes;

/// Runs the request detached on the command stack, with the system resolver, and returns its
/// exit code and writes. The walk asks this thread, Python's, to check signals between packages,
/// between location reads, at least once a second while a GET waits on the network, and before
/// the lines print (as `serve_lsp`'s server does); after an exception from a signal
/// handler (Ctrl-C's
/// `KeyboardInterrupt`) the run removes what it created and the exception propagates uncaught,
/// as for `pietto lsp`. `cli.py`'s `_main` replays writes only from a return, so the run's
/// stderr (TD6 lines) goes to `sys.stderr` first, as `_write_stderr` writes: dropped when it is
/// None, and a failing write never replaces the interrupt.
pub(crate) fn run(py: Python<'_>, request: FetchRequest) -> PyResult<(i64, Vec<Chunk>)> {
    let ((code, chunks), interrupt) = py.detach(move || {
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
                    let resolve: pietto_fetch::Resolve =
                        std::sync::Arc::new(pietto_fetch::system_resolve);
                    let outcome = pietto_fetch::run(&request, &interrupted, &resolve);
                    (outcome, interrupt.take())
                })
            });
            // Ends once the walk has dropped `checks` (it returned or panicked).
            for reply in check_requests {
                let _ = reply.send(Python::attach(|py| py.check_signals()));
            }
            walker
                .join()
                .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
        })
    });
    let Some(interrupt) = interrupt else {
        return Ok((code, chunks));
    };
    let stderr = py.import("sys")?.getattr("stderr")?;
    for chunk in chunks {
        if let Chunk::Stderr(data) = chunk
            && !stderr.is_none()
        {
            let text =
                PyBytes::new(py, &data).call_method1("decode", ("utf-8", "surrogatepass"))?;
            let _ = stderr.call_method1("write", (text,));
        }
    }
    Err(interrupt)
}
