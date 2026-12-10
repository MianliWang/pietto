//! Python's `clean` fixture (`monkeypatch.delenv` of every `PG*` name and of the shared TLS inputs)
//! for a test whose PostgreSQL route reads the process's environment, where the route refuses
//! any such name. The environment is process-wide, so a process that has one (a Windows runner
//! image sets PostgreSQL's `PG*` variables, as may a developer's machine) reruns the calling test
//! alone in a child of its test binary without them. Mounted by pietto-exec's `forge` and by
//! pietto-execution's integration binary.

use std::ffi::OsString;
use std::process::Command;

use pietto_exec::_project::project_execution::AMBIENT_TLS;

/// `true` once the calling test ran, and passed, in a child without the ambient names: the
/// caller returns at once. `false` when this process has none: the test goes on here.
pub fn rerun_clean() -> bool {
    let ambient: Vec<OsString> = (std::env::vars_os())
        .map(|(name, _)| name)
        .filter(|name| {
            let name = name.to_string_lossy();
            name.starts_with("PG") || AMBIENT_TLS.contains(&name.as_ref())
        })
        .collect();
    if ambient.is_empty() {
        return false;
    }
    let thread = std::thread::current();
    // libtest runs each test on a thread of its own named after the test's path.
    let test = thread.name().expect("a test thread");
    let mut child = Command::new(std::env::current_exe().expect("the test binary"));
    child.args([test, "--exact", "--include-ignored"]);
    for name in &ambient {
        child.env_remove(name);
    }
    let output = child.output().expect("a child test run");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success() && stdout.contains("test result: ok. 1 passed"),
        "{test} without {ambient:?}:\n{stdout}{}",
        String::from_utf8_lossy(&output.stderr)
    );
    true
}
