//! `tests/test_sql_postgres_relation_dependencies.py` (base `c32efdd`).

use std::sync::Arc;

use pietto_diag::errors::Severity;
use pietto_ir::ir::model::{RelationIR, RelationSourceIR, ScriptIR, SymbolId, SymbolNamespace};

use super::{
    compile_at, diagnostic_naming, names, postgres, rel, relation_named, source_named, src,
    swapped, text, with_connector,
};

const SOURCE: &str = "shape User:\n    id: UUID\n    email: Text | None\n    active: Bool\n\
source users: User = postgres.table(\"users\")\n";

/// `_compile_ir`: lowered from the analysed script, as the CLI does.
fn compile_ir(source: &str) -> ScriptIR {
    compile_at(source, "relation-dependencies.pietto", true)
}

fn chain_ir() -> ScriptIR {
    compile_ir(&format!(
        "{SOURCE}table active_users:\n    from users\n    where active == True\n    select:\n        \
         id\n        email\nquery active_user_emails:\n    from active_users\n    \
         where email is not None\n    select:\n        normalized_email = lower(email)\n"
    ))
}

/// tests/test_sql_postgres_relation_dependencies.py::test_unresolved_relation_source_target_reports_pie_b1000
#[test]
fn test_unresolved_relation_source_target_reports_pie_b1000() {
    let script_ir = chain_ir();
    let downstream = relation_named(&script_ir, "active_user_emails");
    let unresolved = Arc::new(RelationIR {
        source: Arc::new(RelationSourceIR {
            target: Arc::new(SymbolId {
                namespace: SymbolNamespace::Relation,
                name: "missing_relation".into(),
            }),
            ..(*downstream.source).clone()
        }),
        ..(*downstream).clone()
    });
    let result = postgres(&swapped(
        &script_ir,
        &[(rel(&downstream), rel(&unresolved))],
    ));
    assert_eq!(names(&result), ["active_users"]);
    let diagnostic = diagnostic_naming(&result, "active_user_emails");
    assert_eq!(diagnostic.code, "PIE-B1000");
    assert_eq!(diagnostic.severity, Severity::Error);
    assert!(text(diagnostic).contains("does not resolve to SourceIR or RelationIR"));
}

/// tests/test_sql_postgres_relation_dependencies.py::test_bad_source_connector_still_reports_pie_b1000
#[test]
fn test_bad_source_connector_still_reports_pie_b1000() {
    let script_ir = compile_ir(&format!(
        "{SOURCE}table user_emails:\n    from users\n    select:\n        email\n"
    ));
    let source = source_named(&script_ir, "users");
    let invalid = with_connector(&source, Some("unsupported.table"), None);
    let result = postgres(&swapped(&script_ir, &[(src(&source), src(&invalid))]));
    assert!(result.artifacts.is_empty());
    let diagnostic = diagnostic_naming(&result, "user_emails");
    assert_eq!(diagnostic.code, "PIE-B1000");
    assert!(text(diagnostic).contains("postgres.table(Text)"));
}
