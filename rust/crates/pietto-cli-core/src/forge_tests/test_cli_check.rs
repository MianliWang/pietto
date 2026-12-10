//! `tests/test_cli_check.py` (base `c32efdd`).

use super::{PARSE, SEMANTIC, run, s, scratch, stand_in_parse, write};

/// tests/test_cli_check.py::test_directory_input_reported_as_permission_error_is_a_directory
#[test]
fn test_directory_input_reported_as_permission_error_is_a_directory() {
    for command in [
        &["check"][..],
        &["emit-sql", "--dialect", "postgres"],
        &["explain"],
    ] {
        let directory = scratch().join("models");
        std::fs::create_dir(&directory).expect("a directory");
        // The Windows C runtime reports opening a directory as EACCES (ERROR_ACCESS_DENIED).
        let eacces = if cfg!(windows) { 5 } else { 13 };
        stand_in_parse(Err(pietto_syntax::parser_api::ReadError::Os(
            std::io::Error::from_raw_os_error(eacces),
        )));
        let mut args = vec![command[0], s(&directory)];
        args.extend(&command[1..]);
        let result = run(&args);
        assert_eq!(result.code, 2, "{result:?}");
        assert_eq!(result.out, "");
        assert_eq!(
            result.err,
            format!("{}: error: Is a directory (errno 13)\n", s(&directory))
        );
        assert_eq!(result.stages, PARSE);
    }
}

/// tests/test_cli_check.py::test_check_stops_before_semantic_analysis_after_parser_error
#[test]
fn test_check_stops_before_semantic_analysis_after_parser_error() {
    let path = write(&scratch(), "syntax.pietto", "shape User {\n");
    let result = run(&["check", s(&path)]);
    assert_eq!(result.code, 1, "{result:?}");
    // 0.2.3's output (Q2 (a)): the parser's diagnostic alone.
    assert_eq!(result.out, "");
    assert_eq!(
        result.err,
        format!(
            "{}:1:12 PIE-P1005 error: Braces are not supported as Pietto block delimiters.\n",
            s(&path)
        )
    );
    assert_eq!(result.stages, PARSE);
}

/// tests/test_cli_check.py::test_check_does_not_build_ir_or_emit_sql
#[test]
fn test_check_does_not_build_ir_or_emit_sql() {
    let path = write(&scratch(), "valid.pietto", "shape User:\n    email: Text\n");
    let result = run(&["check", s(&path)]);
    assert_eq!(result.code, 0, "{result:?}");
    assert_eq!(result.out, format!("OK: {}\n", s(&path)));
    assert_eq!(result.stages, SEMANTIC);
}

/// tests/test_cli_check.py::test_check_remains_isolated_from_ir_and_sql
#[test]
fn test_check_remains_isolated_from_ir_and_sql() {
    // `examples/sources/users.pietto`.
    let path = write(
        &scratch(),
        "users.pietto",
        "shape User:\n    id: UUID\n    email: Text | None\n\n\
         source users: User =  postgres.table(\"public.users\")\n\
         source raw_events =  postgres.table(\"public.events\")\n",
    );
    let result = run(&["check", s(&path)]);
    assert_eq!(result.code, 0, "{result:?}");
    assert_eq!(result.out, format!("OK: {}\n", s(&path)));
    assert!(result.err.contains("PIE-S2303 warning:"), "{result:?}");
    assert!(!result.err.contains(" error:"), "{result:?}");
    assert_eq!(result.stages, SEMANTIC);
}
