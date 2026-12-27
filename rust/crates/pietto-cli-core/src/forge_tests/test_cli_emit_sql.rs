//! `tests/test_cli_emit_sql.py` (base `c32efdd`), lane l5fp-front2.

use super::{
    IR, PARSE, SEMANTIC, SQL, artifact, diagnostic, run, s, scratch, stand_in_ir, stand_in_sql,
    write,
};

const SOURCE: &str = "shape User:\n    id: UUID\n    email: Text\n    active: Bool\n\
                      source users: User = postgres.table(\"users\")\n";

/// `cli.main(["emit-sql", path, "--dialect", "postgres"])`.
fn emit(path: &str) -> super::Run {
    run(&["emit-sql", path, "--dialect", "postgres"])
}

/// tests/test_cli_emit_sql.py::test_emit_sql_parser_error_stops_before_later_stages
#[test]
fn test_emit_sql_parser_error_stops_before_later_stages() {
    let path = write(&scratch(), "syntax.pietto", "shape User {\n");
    let result = emit(s(&path));
    assert_eq!(result.code, 1, "{result:?}");
    assert_eq!(result.out, "");
    assert!(result.err.contains("PIE-P1005 error:"), "{result:?}");
    assert_eq!(result.stages, PARSE);
}

/// tests/test_cli_emit_sql.py::test_emit_sql_semantic_error_stops_before_ir
#[test]
fn test_emit_sql_semantic_error_stops_before_ir() {
    let path = write(
        &scratch(),
        "semantic.pietto",
        "shape User:\n    email: MissingType\n",
    );
    let result = emit(s(&path));
    assert_eq!(result.code, 1, "{result:?}");
    assert_eq!(result.out, "");
    assert!(
        (result.err).contains("PIE-S2002 error: Unknown type: MissingType"),
        "{result:?}"
    );
    assert_eq!(result.stages, SEMANTIC);
}

/// tests/test_cli_emit_sql.py::test_emit_sql_deep_expression_stops_before_ir_without_traceback
#[test]
fn test_emit_sql_deep_expression_stops_before_ir_without_traceback() {
    let expression = vec!["1"; 1200].join(" + ");
    let path = write(
        &scratch(),
        "deep-expression.pietto",
        &format!("derive total() -> Int:\n    return {expression}\n"),
    );
    let result = emit(s(&path));
    assert_eq!(result.code, 1, "{result:?}");
    assert_eq!(result.out, "");
    assert!(
        (result.err).contains(&format!("{}:1:1 PIE-S2006 error:", s(&path))),
        "{result:?}"
    );
    assert!(result.err.contains("recursion limit"), "{result:?}");
    assert!(!result.err.contains("Traceback"), "{result:?}");
    assert!(!result.err.contains("RecursionError"), "{result:?}");
    assert_eq!(result.stages, SEMANTIC);
}

/// tests/test_cli_emit_sql.py::test_emit_sql_ir_error_stops_before_backend
#[test]
fn test_emit_sql_ir_error_stops_before_backend() {
    let path = write(&scratch(), "ir-error.pietto", SOURCE);
    stand_in_ir(vec![diagnostic(
        Some(s(&path)),
        "PIE-I1000",
        "missing semantic fact",
    )]);
    let result = emit(s(&path));
    assert_eq!(result.code, 1, "{result:?}");
    assert_eq!(result.out, "");
    assert_eq!(
        result.err,
        format!("{}:1:1 PIE-I1000 error: missing semantic fact\n", s(&path))
    );
    assert_eq!(result.stages, IR);
}

/// tests/test_cli_emit_sql.py::test_emit_sql_backend_error_returns_one_and_stays_on_stderr
#[test]
fn test_emit_sql_backend_error_returns_one_and_stays_on_stderr() {
    let path = write(&scratch(), "backend-error.pietto", SOURCE);
    stand_in_sql(
        vec![],
        vec![diagnostic(
            Some(s(&path)),
            "PIE-B1000",
            "unsupported backend case",
        )],
    );
    let result = emit(s(&path));
    assert_eq!(result.code, 1, "{result:?}");
    assert_eq!(result.out, "");
    assert_eq!(
        result.err,
        format!(
            "{}:1:1 PIE-B1000 error: unsupported backend case\n",
            s(&path)
        )
    );
    assert_eq!(result.stages, SQL);
}

/// tests/test_cli_emit_sql.py::test_emit_sql_can_print_artifacts_and_backend_diagnostics_together
#[test]
fn test_emit_sql_can_print_artifacts_and_backend_diagnostics_together() {
    let path = write(&scratch(), "mixed-result.pietto", SOURCE);
    stand_in_sql(
        vec![artifact(
            "supported",
            "SELECT \"id\" AS \"id\"\nFROM \"users\"",
        )],
        vec![diagnostic(
            Some(s(&path)),
            "PIE-B1000",
            "one relation unsupported",
        )],
    );
    let result = emit(s(&path));
    assert_eq!(result.code, 1, "{result:?}");
    assert_eq!(
        result.out,
        "-- supported\nSELECT \"id\" AS \"id\"\nFROM \"users\";\n"
    );
    assert!(
        (result.err).contains("PIE-B1000 error: one relation unsupported"),
        "{result:?}"
    );
    assert_eq!(result.stages, SQL);
}

/// tests/test_cli_emit_sql.py::test_emit_sql_unsupported_dialect_is_usage_error
#[test]
fn test_emit_sql_unsupported_dialect_is_usage_error() {
    let path = write(&scratch(), "valid.pietto", SOURCE);
    let result = run(&["emit-sql", s(&path), "--dialect", "oracle"]);
    assert_eq!(result.code, 2, "{result:?}");
    assert_eq!(result.out, "");
    assert!(
        result.err.contains("invalid choice: 'oracle'"),
        "{result:?}"
    );
    assert!(result.stages.is_empty(), "{result:?}");
}

/// tests/test_cli_emit_sql.py::test_check_still_does_not_build_ir_or_emit_sql
#[test]
fn test_check_still_does_not_build_ir_or_emit_sql() {
    let path = write(&scratch(), "valid-check.pietto", SOURCE);
    let result = run(&["check", s(&path)]);
    assert_eq!(result.code, 0, "{result:?}");
    assert_eq!(result.out, format!("OK: {}\n", s(&path)));
    assert_eq!(result.err, "");
    assert_eq!(result.stages, SEMANTIC);
}

/// `--kind check` analyses the rules of a file whose rules times fields pass one batch in several
/// analyses, each of its own copy of the file, and none after the output limit.
#[test]
fn check_rules_are_analysed_in_batches_that_the_output_limit_stops() {
    let emit = |fields: usize| {
        let shape: String = (0..fields)
            .map(|field| format!("    f{field:062}: Pos | None\n"))
            .collect();
        let source = format!(
            "type Pos = Int ensure self > 0\nshape S:\n{shape}source s: S = postgres.table(\"s\")\n"
        );
        let path = write(&scratch(), "wide.pietto", &source);
        run(&[
            "emit-sql",
            s(&path),
            "--dialect",
            "postgres",
            "--kind",
            "check",
        ])
    };
    let result = emit(250);
    assert_eq!((result.code, result.err.as_str()), (0, ""));
    assert_eq!(result.out.matches(" rows\n").count(), 250);
    let batches =
        |result: &super::Run| result.stages.iter().filter(|stage| **stage == "ir").count();
    assert_eq!(batches(&result), 2, "{:?}", result.stages);
    let result = emit(700);
    assert_eq!((result.code, result.out.as_str()), (1, ""));
    assert_eq!(result.err.matches("output limit").count(), 1);
    // All 700 rules would take 10.
    assert!(batches(&result) < 7, "{}", batches(&result));
}
