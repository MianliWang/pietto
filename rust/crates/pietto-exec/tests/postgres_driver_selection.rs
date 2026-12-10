//! The PostgreSQL route's driver check (PL.149; ALPHA-COMPAT 5, lane l5pgdeps): the client is
//! compiled in, so `pietto[execute-postgres]` pins PyArrow alone and the shell's pin check is
//! asked for PyArrow only: no psycopg distribution is checked, found or imported, and
//! `PSYCOPG_IMPL` is not read. The MySQL route's check is the same (lane l5depsdrop): its
//! connector is compiled in, so no mysql-connector-python distribution is checked or imported.
#![forbid(unsafe_code)]

use pietto_exec::_project::project_execution::{Origin, PIN_CHECK, Pin, PinCheck};
use pietto_exec::_project::project_execution_postgres::drivers;
use pietto_plan::_project::project_sql_plan::Raised;

const CHILD: &str = "PIETTO_PSYCOPG_IMPL_CHILD";
// The test's path from the binary's root (`tests/main.rs` mounts this module).
const PATH: &str =
    "postgres_driver_selection::the_driver_check_is_pyarrow_alone_and_ignores_psycopg_impl";
const MYSQL: &str = "postgres_driver_selection::the_mysql_driver_check_is_pyarrow_alone";
/// The one question a row route's driver check asks the shell.
const EXPECTED: &str =
    r#"PIN_CHECK [("pyarrow", "26.0.1", Some("pyarrow"))] ARROW_DEPENDENCY_VERSION []"#;

/// Prints what the shell's pin check was asked, as one line.
fn asked(pins: &[Pin<'_>], word: &str, origins: &[Origin<'_>]) -> Result<(), Raised> {
    println!("PIN_CHECK {pins:?} {word} {origins:?}");
    Ok(())
}

#[test]
fn the_driver_check_is_pyarrow_alone_and_ignores_psycopg_impl() {
    if std::env::var_os(CHILD).is_some() {
        PIN_CHECK.set(asked as PinCheck).expect("one pin check");
        drivers().expect("checked");
        return;
    }
    // The environment is process-wide: each value runs in a child of this binary.
    for implementation in [None, Some("python"), Some("c"), Some("binary")] {
        let mut child = std::process::Command::new(std::env::current_exe().expect("test binary"));
        child.env_clear().env(CHILD, "1");
        if let Some(implementation) = implementation {
            child.env("PSYCOPG_IMPL", implementation);
        }
        let output = child
            .args(["--exact", "--nocapture", "--test-threads=1", PATH])
            .output()
            .expect("child process");
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success(), "{stdout}");
        // libtest prints the child's line after its own `test ... ` prefix.
        assert!(stdout.contains(EXPECTED), "{implementation:?}: {stdout}");
    }
}

#[test]
fn the_mysql_driver_check_is_pyarrow_alone() {
    if std::env::var_os(CHILD).is_some() {
        PIN_CHECK.set(asked as PinCheck).expect("one pin check");
        pietto_exec::_project::project_execution_mysql_native::drivers().expect("checked");
        return;
    }
    let output = std::process::Command::new(std::env::current_exe().expect("test binary"))
        .env_clear()
        .env(CHILD, "1")
        .args(["--exact", "--nocapture", "--test-threads=1", MYSQL])
        .output()
        .expect("child process");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success() && stdout.contains(EXPECTED),
        "{stdout}"
    );
}
