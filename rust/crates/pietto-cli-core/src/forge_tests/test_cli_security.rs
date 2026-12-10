//! `tests/test_cli_security.py` (base `c32efdd`), lane l5fp-front1.

use super::{SEMANTIC, diagnostic, run, s, scratch, stand_in_sql, write};

const SOURCE: &str = "shape User:\n    email: Text\nsource users: User = postgres.table(\"users\")\n\
                      table user_emails:\n    from users\n    select:\n        email\n";

/// `_emit(input_path, output_path)`.
fn emit(path: &str, output: &str) -> super::Run {
    run(&[
        "emit-sql",
        path,
        "--dialect",
        "postgres",
        "--output",
        output,
    ])
}

/// tests/test_cli_security.py::test_psec_002_semantic_recursion_stops_emit_sql_before_ir_and_backend
#[test]
fn test_psec_002_semantic_recursion_stops_emit_sql_before_ir_and_backend() {
    let expression = vec!["1"; 1200].join(" + ");
    let source = format!("derive total() -> Int:\n    return {expression}\n");
    let parsed = pietto_syntax::parser_api::parse_source(
        &source,
        Some(pietto_diag::errors::StrOrPath::Str(&pyvalue::PyStr::from(
            "deep-semantic.pietto",
        ))),
    );
    assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
    let mut nodes = parsed.nodes;
    let checked =
        pietto_semantic::semantic::analyzer::analyze(&mut nodes, parsed.ast.expect("an AST"), None);
    let codes: Vec<_> = checked
        .diagnostics
        .iter()
        .map(|d| d.code.as_str())
        .collect();
    assert_eq!(codes, ["PIE-S2006"]);
    assert!(
        checked.diagnostics[0]
            .message
            .contains(&pyvalue::PyStr::from("recursion limit"))
    );

    let dir = scratch();
    let path = write(&dir, "deep-semantic.pietto", &source);
    let result = run(&["emit-sql", s(&path), "--dialect", "postgres"]);
    assert_eq!(result.code, 1, "{result:?}");
    assert_eq!(
        result.stages, SEMANTIC,
        "IR and SQL must not run after semantic recursion"
    );
    assert_eq!(result.out, "");
    assert!(result.err.contains("PIE-S2006 error:"), "{result:?}");
    assert!(!result.err.contains("Traceback") && !result.err.contains("RecursionError"));
}

/// tests/test_cli_security.py::test_psec_005_backend_error_neither_creates_nor_truncates_output
#[test]
fn test_psec_005_backend_error_neither_creates_nor_truncates_output() {
    let dir = scratch();
    let input = write(&dir, "input.pietto", SOURCE);
    let existing = write(&dir, "existing.sql", "original SQL\n");
    let missing = dir.join("missing.sql");
    let refusal = || {
        stand_in_sql(
            Vec::new(),
            vec![diagnostic(
                Some(s(&input)),
                "PIE-B1000",
                "unsupported backend case",
            )],
        );
    };

    refusal();
    assert_eq!(emit(s(&input), s(&existing)).code, 1);
    assert_eq!(
        std::fs::read_to_string(&existing).unwrap(),
        "original SQL\n"
    );

    refusal();
    let result = emit(s(&input), s(&missing));
    assert_eq!(result.code, 1, "{result:?}");
    assert_eq!(result.out, "");
    assert!(result.err.contains("PIE-B1000 error:"), "{result:?}");
    assert!(!missing.exists());
}
