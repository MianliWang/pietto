//! `tests/test_sql_mysql_api.py` (base `c32efdd`).

use pietto_ir::ir::model::ScriptIR;
use pietto_sql::sql::model::SqlResult;

use super::{compile_at, mysql, names};

const RELATION_SOURCE: &str = "type Email = Text\nenum Status:\n    active\n\
constraint valid_email(email: Text) -> Bool:\n    return email is not None\n\
derive normalize_email(email: Text) -> Text:\n    return trim(email)\n\
shape User:\n    email: Email\nsource users: User = mysql.table(\"users\")\n\
table first:\n    from users\n    select:\n        email\n\
query second:\n    from first\n    select:\n        email\n";

/// tests/test_sql_mysql_api.py::test_mysql_backend_does_not_run_frontend_or_ir_builder
///
/// INDEX §4 forbid: `emit_mysql_sql` takes only `&ScriptIR` and a flag (no source text, AST
/// arena or semantic model), so parsing, analysis and lowering cannot run inside it
/// (type-enforced); the public half runs here.
#[test]
fn test_mysql_backend_does_not_run_frontend_or_ir_builder() {
    let script_ir = compile_at(RELATION_SOURCE, "mysql-api.pietto", false);
    let emit: fn(&ScriptIR) -> SqlResult = mysql;
    let result = emit(&script_ir);
    assert_eq!(names(&result), ["first", "second"]);
    assert!(result.diagnostics.is_empty());
}
