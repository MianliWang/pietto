//! `tests/test_cli_output.py` (base `c32efdd`), lane l5fp-front2.

use super::{SEMANTIC, SQL, artifact, diagnostic, run, s, scratch, stand_in_sql, write};

const SOURCE: &str = "shape User:\n    id: UUID\n    email: Text\n    active: Bool\n\
                      source users: User = postgres.table(\"users\")\n";

/// tests/test_cli_output.py::test_emit_sql_backend_error_does_not_create_output_file
#[test]
fn test_emit_sql_backend_error_does_not_create_output_file() {
    let dir = scratch();
    let path = write(&dir, "backend-error.pietto", SOURCE);
    let output = dir.join("backend-error.sql");
    stand_in_sql(
        vec![artifact(
            "partial",
            "SELECT \"id\" AS \"id\"\nFROM \"users\"",
        )],
        vec![diagnostic(
            Some(s(&path)),
            "PIE-B1000",
            "unsupported backend case",
        )],
    );
    let result = run(&[
        "emit-sql",
        s(&path),
        "--dialect",
        "postgres",
        "--output",
        s(&output),
    ]);
    assert_eq!(result.code, 1, "{result:?}");
    assert_eq!(result.out, "");
    assert!(result.err.contains("PIE-B1000 error:"), "{result:?}");
    assert!(!output.exists());
    assert_eq!(result.stages, SQL);
}

/// tests/test_cli_output.py::test_check_behavior_remains_unchanged
#[test]
fn test_check_behavior_remains_unchanged() {
    let path = write(&scratch(), "valid-check.pietto", SOURCE);
    let result = run(&["check", s(&path)]);
    assert_eq!(result.code, 0, "{result:?}");
    assert_eq!(result.out, format!("OK: {}\n", s(&path)));
    assert_eq!(result.err, "");
    assert_eq!(result.stages, SEMANTIC);
}
