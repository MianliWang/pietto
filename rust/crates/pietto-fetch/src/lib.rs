//! `pietto fetch` (Phase84): places each absent dependency package of a project at its mount,
//! from a stream whose SHA-256 equals the declaring entry's pin, verified and validated before
//! any byte is written. The shell (`pietto-native`) runs it for `ShellEnd::Fetch`.
//!
//! The run: refuse Windows (TD5); open each `--from` (TL3, TL5, TL2); walk the dependency graph
//! top-down in declaration order from the root, as the load plan does, placing each absent mount
//! from the first location that holds its stream (`walk`); then the loader judges the whole
//! project as `check --project` does, and only then are the lines printed. A failure prints the
//! loader's texts or one of fetch's own, removes what this run created, and exits 2.
#![forbid(unsafe_code)]

use pietto_cli_core::cli::{self, Chunk, FetchRequest};
use pyvalue::PyStr;

#[cfg(unix)]
mod names;
#[cfg(all(test, unix))]
mod tests;
#[cfg(unix)]
mod texts;
#[cfg(unix)]
mod walk;

/// The exit code of every refusal.
const REFUSED: i64 = 2;

/// One of fetch's own refusals: its kind and its text, slots escaped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal {
    pub kind: &'static str,
    pub text: PyStr,
}

fn refusal(kind: &'static str, parts: &[&PyStr]) -> Refusal {
    let mut text = PyStr::new();
    for part in parts {
        text.push_pystr(part);
    }
    Refusal { kind, text }
}

/// Prints one refusal on stderr: `pietto fetch: error: <kind>: <text>`.
fn print_refusal(refusal: &Refusal) {
    let mut line = PyStr::from(format!("pietto fetch: error: {}: ", refusal.kind));
    line.push_pystr(&refusal.text);
    line.push_str("\n");
    cli::_write_stderr_py(&line);
}

/// Runs `pietto fetch` for `request`: the exit code and the writes, in order, for the shell to
/// replay. `interrupted` is polled between packages, between location reads and once more
/// before the lines print; once it answers true the run removes what it created and exits 2,
/// printing nothing of its own.
#[must_use]
pub fn run(request: &FetchRequest, interrupted: &dyn Fn() -> bool) -> (i64, Vec<Chunk>) {
    let (code, stdout, stderr) = cli::capture(|| fetch(request, interrupted));
    let mut chunks = Vec::new();
    if !stdout.is_empty() {
        chunks.push(Chunk::Text(stdout));
    }
    if !stderr.is_empty() {
        chunks.push(Chunk::Stderr(stderr));
    }
    (code, chunks)
}

#[cfg(unix)]
fn fetch(request: &FetchRequest, interrupted: &dyn Fn() -> bool) -> i64 {
    walk::run(request, interrupted, walk::LIMITS)
}

/// TD5, before any location is read: Windows has no directory-relative create route.
#[cfg(not(unix))]
fn fetch(_request: &FetchRequest, _interrupted: &dyn Fn() -> bool) -> i64 {
    print_refusal(&refusal(
        "fetch_destination",
        &[&PyStr::from(
            "pietto fetch is unavailable on Windows; place each package directory by hand.",
        )],
    ));
    REFUSED
}
