//! `tests/test_semantic_satisfying_semantics.py` (base `c32efdd`).

use super::{SEMANTIC, json, run, s, scratch, write};

/// `_grouped_relation(projections=("region", "total_amount = sum(amount)"),
/// satisfying="missing > 1000")`.
const SOURCE: &str = "shape Order:\n    region: Text\n    status: Text\n    active: Bool\n    \
                      amount: Int\n    tax: Int\n    score: Float\n\
                      source orders: Order = postgres.table(\"orders\")\n\
                      table high_value_regions:\n    from orders\n    group by:\n        region\n    \
                      select:\n        region\n        total_amount = sum(amount)\n    having:\n        \
                      missing > 1000\n";

/// tests/test_semantic_satisfying_semantics.py::test_emit_sql_text_invalid_satisfying_fails_before_ir_and_sql
#[test]
fn test_emit_sql_text_invalid_satisfying_fails_before_ir_and_sql() {
    let path = write(&scratch(), "satisfying.pietto", SOURCE);
    let result = run(&["emit-sql", s(&path), "--dialect", "postgres"]);
    assert_eq!(result.code, 1, "{result:?}");
    assert_eq!(result.out, "");
    assert!(
        result
            .err
            .contains("PIE-S2324 error: Unknown select output in having: missing"),
        "{result:?}"
    );
    assert_eq!(result.stages, SEMANTIC);
}

/// tests/test_semantic_satisfying_semantics.py::test_emit_sql_json_invalid_satisfying_fails_without_artifacts
#[test]
fn test_emit_sql_json_invalid_satisfying_fails_without_artifacts() {
    let path = write(&scratch(), "satisfying.pietto", SOURCE);
    let result = run(&[
        "emit-sql",
        s(&path),
        "--dialect",
        "postgres",
        "--format=json",
    ]);
    assert_eq!(result.code, 1, "{result:?}");
    let document = result.json();
    assert_eq!(document["ok"], false);
    assert_eq!(document["artifacts"], json!([]));
    assert_eq!(result.codes(), ["PIE-S2324"]);
    assert_eq!(result.stages, SEMANTIC);
}
