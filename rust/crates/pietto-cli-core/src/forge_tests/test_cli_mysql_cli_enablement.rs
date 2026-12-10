//! `tests/test_cli_mysql_cli_enablement.py` (base `c32efdd`).

use super::{SEMANTIC, SQL, run, s, scratch, write};

/// tests/test_cli_mysql_cli_enablement.py::test_unknown_text_and_json_dialects_still_exit_two_before_parsing
#[test]
fn test_unknown_text_and_json_dialects_still_exit_two_before_parsing() {
    let text = run(&["emit-sql", "missing.pietto", "--dialect", "oracle"]);
    assert_eq!(text.code, 2, "{text:?}");
    assert_eq!(text.out, "");
    assert!(text.err.contains("invalid choice: 'oracle'"), "{text:?}");
    assert!(text.stages.is_empty(), "{text:?}");

    let result = run(&[
        "emit-sql",
        "missing.pietto",
        "--dialect",
        "oracle",
        "--format=json",
    ]);
    assert_eq!(result.code, 2, "{result:?}");
    let document = result.json();
    assert_eq!(document["dialect"], "oracle");
    assert_eq!(document["cli_errors"][0]["kind"], "unsupported_dialect");
    assert!(result.stages.is_empty(), "{result:?}");
}

/// tests/test_cli_mysql_cli_enablement.py::test_closed_dispatch_passes_only_script_ir_to_selected_backend
///
/// The backend receives only the script IR: `_emitted` passes it a `&ScriptIR` (type-enforced);
/// it runs once, as the last stage.
#[test]
fn test_closed_dispatch_passes_only_script_ir_to_selected_backend() {
    let path = write(&scratch(), "metadata.pietto", "type Age = Int\n");
    let result = run(&["emit-sql", s(&path), "--dialect", "mysql"]);
    assert_eq!(result.code, 0, "{result:?}");
    assert_eq!(result.stages, SQL);
    assert_eq!(result.out, "");
}

/// tests/test_cli_mysql_cli_enablement.py::test_mysql_remains_private_and_check_is_unchanged
///
/// `pietto_sql::sql` re-exports neither `emit_mysql_sql` nor an `emit_sql` (type-enforced: the
/// `compile_fail` doctests on `crate::ForgeWitnesses`).
#[test]
fn test_mysql_remains_private_and_check_is_unchanged() {
    let path = write(&scratch(), "check.pietto", "type Age = Int\n");
    let result = run(&["check", s(&path)]);
    assert_eq!(result.code, 0, "{result:?}");
    assert_eq!(result.out, format!("OK: {}\n", s(&path)));
    assert_eq!(result.err, "");
    assert_eq!(result.stages, SEMANTIC);
}
