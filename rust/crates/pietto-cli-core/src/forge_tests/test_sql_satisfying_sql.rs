//! `tests/test_sql_satisfying_sql.py` (base `c32efdd`), lane l5fp-qbir2: the two rows that
//! forbid IR lowering and SQL emission (`_forbid_ir_and_sql`) on a source whose HAVING names
//! an unknown output; the stage trace shows the command returns after semantics.

use super::{SEMANTIC, run, s, scratch, write};

/// `_invalid_satisfying_source()`.
const INVALID_SATISFYING_SOURCE: &str = "shape Order:\n    region: Text\n    amount: Int\n\
source orders: Order = postgres.table(\"orders\")\n\
table revenue:\n    from orders\n    group by:\n        region\n    select:\n        region\n\
\x20       total_amount = sum(amount)\n    having:\n        missing > 1000\n";

/// tests/test_sql_satisfying_sql.py::test_invalid_source_satisfying_still_fails_before_text_sql
#[test]
fn test_invalid_source_satisfying_still_fails_before_text_sql() {
    let path = write(&scratch(), "satisfying.pietto", INVALID_SATISFYING_SOURCE);
    let result = run(&["emit-sql", s(&path), "--dialect", "postgres"]);
    assert_eq!(result.code, 1, "{result:?}");
    assert_eq!(result.out, "");
    assert!(
        (result.err).contains("PIE-S2324 error: Unknown select output in having: missing"),
        "{result:?}"
    );
    assert_eq!(result.stages, SEMANTIC);
}

/// tests/test_sql_satisfying_sql.py::test_invalid_source_satisfying_json_output_does_not_replace_file
#[test]
fn test_invalid_source_satisfying_json_output_does_not_replace_file() {
    let dir = scratch();
    let path = write(&dir, "satisfying.pietto", INVALID_SATISFYING_SOURCE);
    let output = write(&dir, "out.sql", "old SQL\n");
    let result = run(&[
        "emit-sql",
        s(&path),
        "--dialect",
        "postgres",
        "--format=json",
        "--output",
        s(&output),
    ]);
    assert_eq!(result.code, 1, "{result:?}");
    let document = result.json();
    assert_eq!(document["ok"], false);
    assert_eq!(document["artifacts"], super::json!([]));
    assert_eq!(
        document["output"],
        super::json!({"path": s(&output), "written": false})
    );
    let codes: Vec<_> = (document["diagnostics"]
        .as_array()
        .expect("diagnostics")
        .iter())
    .map(|diagnostic| diagnostic["code"].clone())
    .collect();
    assert_eq!(codes, ["PIE-S2324"]);
    assert_eq!(std::fs::read_to_string(&output).unwrap(), "old SQL\n");
    assert_eq!(result.stages, SEMANTIC);
}
