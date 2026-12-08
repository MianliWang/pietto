//! The PostgreSQL route's driver check (PL.149, owner option C; ALPHA-COMPAT): the pinned
//! psycopg and psycopg-binary distributions from their metadata alone. The shell's pin check gets
//! no module to import, only the files to find (where `PSYCOPG_IMPL` or a findable `psycopg_c`
//! would steer psycopg's import), and `PSYCOPG_IMPL` is not read: the client is compiled in.
#![forbid(unsafe_code)]

use pietto_exec::_project::project_execution::{Origin, PIN_CHECK, Pin, PinCheck};
use pietto_exec::_project::project_execution_postgres::drivers;
use pietto_plan::_project::project_sql_plan::Raised;

const CHILD: &str = "PIETTO_PSYCOPG_IMPL_CHILD";
const PATH: &str = "the_driver_check_imports_nothing_and_ignores_psycopg_impl";

/// Prints what the shell's pin check was asked, as one line.
fn asked(pins: &[Pin<'_>], word: &str, origins: &[Origin<'_>]) -> Result<(), Raised> {
    println!("PIN_CHECK {pins:?} {word} {origins:?}");
    Ok(())
}

#[test]
fn the_driver_check_imports_nothing_and_ignores_psycopg_impl() {
    if std::env::var_os(CHILD).is_some() {
        PIN_CHECK.set(asked as PinCheck).expect("one pin check");
        drivers().expect("checked");
        return;
    }
    let expected = r#"PIN_CHECK [("psycopg", "3.3.9", None), ("psycopg-binary", "3.3.9", None)] EXECUTION_DRIVER_VERSION [("psycopg-binary", "3.3.9", "psycopg_binary"), ("psycopg", "3.3.9", "psycopg")]"#;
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
        assert!(stdout.contains(expected), "{implementation:?}: {stdout}");
    }
}
