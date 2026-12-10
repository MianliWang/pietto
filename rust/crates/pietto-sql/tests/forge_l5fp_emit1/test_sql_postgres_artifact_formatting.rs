//! `tests/test_sql_postgres_artifact_formatting.py` (base `c32efdd`).

use super::{
    compile_at, definition_name, names, postgres, rel, relation_named, source_named, src, swapped,
    with_connector, with_first_callee,
};

const BASE_SOURCE: &str = "shape User:\n    id: UUID\n    email: Text | None\n    active: Bool\n\
source users: User = postgres.table(\"users\")\n";

/// tests/test_sql_postgres_artifact_formatting.py::test_artifacts_and_diagnostics_coexist_in_source_order
#[test]
fn test_artifacts_and_diagnostics_coexist_in_source_order() {
    let script_ir = compile_at(
        &format!(
            "{BASE_SOURCE}source backup: User = postgres.table(\"backup\")\n\
             table first_ok:\n    from users\n    select:\n        email\n\
             table first_bad:\n    from backup\n    select:\n        email\n\
             query second_ok:\n    from first_ok\n    select:\n        email\n\
             query second_bad:\n    from users\n    select:\n        normalized = lower(email)\n"
        ),
        "artifact-formatting.pietto",
        false,
    );
    let backup = source_named(&script_ir, "backup");
    let first_bad = relation_named(&script_ir, "first_bad");
    let second_bad = relation_named(&script_ir, "second_bad");
    let invalid_backup = with_connector(&backup, Some("unsupported.table"), None);
    let invalid_second_bad = with_first_callee(&second_bad, "unsupported", false);
    let result = postgres(&swapped(
        &script_ir,
        &[
            (src(&backup), src(&invalid_backup)),
            (rel(&second_bad), rel(&invalid_second_bad)),
        ],
    ));
    assert_eq!(names(&result), ["first_ok", "second_ok"]);
    let pairs: Vec<_> = (result.diagnostics.iter())
        .map(|d| (d.code.as_str(), definition_name(d)))
        .collect();
    assert_eq!(
        pairs,
        [
            ("PIE-B1000", first_bad.name.as_str()),
            ("PIE-B1000", second_bad.name.as_str())
        ]
    );
}
