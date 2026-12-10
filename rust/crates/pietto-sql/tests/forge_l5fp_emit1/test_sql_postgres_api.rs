//! `tests/test_sql_postgres_api.py` (base `c32efdd`).

use pietto_ir::ir::model::{DefinitionIR, ScriptIR};
use pietto_sql::sql::model::SqlResult;

use super::{
    compile_at, definition_name, names, postgres, rel, relation_named, source_named, src, swapped,
    with_connector, with_first_callee,
};

pub const PIPELINE_SOURCE: &str = "type Email = Text\nenum Status:\n    active\n\
constraint valid_email(email: Text) -> Bool:\n    return email is not None\n\
derive normalize_email(email: Text) -> Text:\n    return lower(trim(email))\n\
shape User:\n    id: UUID\n    email: Text\n    active: Bool\n\
source users: User = postgres.table(\"users\")\n\
table active_users:\n    from users\n    where active == True\n    select:\n        id\n        \
normalized_email = lower(trim(email))\n\
query active_user_emails:\n    from active_users\n    where matches(normalized_email, \"@\")\n    \
select:\n        normalized_email\n";

fn compile_ir(source: &str) -> ScriptIR {
    compile_at(source, "sql-postgres-api.pietto", false)
}

/// tests/test_sql_postgres_api.py::test_sql_entry_point_accepts_script_ir_without_running_earlier_stages
///
/// INDEX §4 forbid: `emit_postgres_sql` takes only `&ScriptIR` (no source text, AST arena or
/// semantic model), so parsing, analysis and lowering cannot run inside it (type-enforced:
/// `fn(&ScriptIR) -> SqlResult`); the public half runs here.
#[test]
fn test_sql_entry_point_accepts_script_ir_without_running_earlier_stages() {
    let script_ir = compile_ir(PIPELINE_SOURCE);
    let emit: fn(&ScriptIR) -> SqlResult = postgres;
    let result = emit(&script_ir);
    assert_eq!(names(&result), ["active_users", "active_user_emails"]);
    assert!(result.diagnostics.is_empty());
}

/// tests/test_sql_postgres_api.py::test_empty_and_metadata_only_ir_are_successful_noops
#[test]
fn test_empty_and_metadata_only_ir_are_successful_noops() {
    let full_ir = compile_ir(PIPELINE_SOURCE);
    let users = source_named(&full_ir, "users");
    let invalid_users = with_connector(&users, Some("unsupported.table"), None);
    let swapped_ir = swapped(&full_ir, &[(src(&users), src(&invalid_users))]);
    let metadata_ir = ScriptIR {
        definitions: (swapped_ir.definitions.into_iter())
            .filter(|d| !matches!(d, DefinitionIR::RelationIR(_)))
            .collect(),
    };
    let empty = SqlResult {
        artifacts: vec![],
        diagnostics: vec![],
    };
    assert_eq!(
        postgres(&ScriptIR {
            definitions: vec![]
        }),
        empty
    );
    assert_eq!(postgres(&metadata_ir), empty);
}

/// tests/test_sql_postgres_api.py::test_supported_artifacts_and_ordered_backend_diagnostics_can_coexist
#[test]
fn test_supported_artifacts_and_ordered_backend_diagnostics_can_coexist() {
    let script_ir = compile_ir(&format!(
        "{PIPELINE_SOURCE}source backup: User = postgres.table(\"backup\")\n\
         table bad_connector:\n    from backup\n    select:\n        email\n\
         query bad_expression:\n    from active_users\n    select:\n        \
         normalized = lower(normalized_email)\n"
    ));
    let backup = source_named(&script_ir, "backup");
    let bad_expression = relation_named(&script_ir, "bad_expression");
    let invalid_backup = with_connector(&backup, Some("unsupported.table"), None);
    let invalid_expression = with_first_callee(&bad_expression, "unsupported", false);
    let result = postgres(&swapped(
        &script_ir,
        &[
            (src(&backup), src(&invalid_backup)),
            (rel(&bad_expression), rel(&invalid_expression)),
        ],
    ));
    assert_eq!(names(&result), ["active_users", "active_user_emails"]);
    let pairs: Vec<_> = (result.diagnostics.iter())
        .map(|d| (d.code.as_str(), definition_name(d)))
        .collect();
    assert_eq!(
        pairs,
        [
            ("PIE-B1000", "bad_connector"),
            ("PIE-B1000", "bad_expression")
        ]
    );
}
