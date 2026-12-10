//! `tests/test_sql_postgres_metadata.py` (base `c32efdd`).

use pietto_diag::errors::Severity;
use pietto_ir::ir::model::{DefinitionIR, RelationIR, ScriptIR};
use pietto_sql::sql::model::SqlResult;

use super::{codes, compile_at, postgres, rel, src, swapped, text, with_connector};

const METADATA_SOURCE: &str = "type Email = Text\nenum Status:\n    active\n\
constraint valid_email(email: Text) -> Bool:\n    return email is not None\n\
derive normalize_email(email: Text) -> Text:\n    return trim(email)\n\
shape User:\n    email: Email\nsource users: User = postgres.table(\"users\")\n";

const USER_EMAILS: &str = "table user_emails:\n    from users\n    select:\n        email\n";

fn compile_ir(source: &str) -> ScriptIR {
    compile_at(source, "postgres-metadata.pietto", false)
}

/// `_replace_source_connector`: the one source's connector renamed `unsupported.table`.
fn replace_source_connector(script_ir: &ScriptIR) -> ScriptIR {
    let source = (script_ir.definitions.iter())
        .find_map(|d| match d {
            DefinitionIR::SourceIR(s) => Some(s.clone()),
            _ => None,
        })
        .expect("a source");
    let invalid = with_connector(&source, Some("unsupported.table"), None);
    swapped(script_ir, &[(src(&source), src(&invalid))])
}

/// tests/test_sql_postgres_metadata.py::test_bad_connector_is_ignored_until_a_relation_uses_the_source
#[test]
fn test_bad_connector_is_ignored_until_a_relation_uses_the_source() {
    let metadata_ir = compile_ir(METADATA_SOURCE);
    assert_eq!(
        postgres(&replace_source_connector(&metadata_ir)),
        SqlResult {
            artifacts: vec![],
            diagnostics: vec![]
        }
    );

    let relation_ir = compile_ir(&format!("{METADATA_SOURCE}{USER_EMAILS}"));
    let result = postgres(&replace_source_connector(&relation_ir));
    assert!(result.artifacts.is_empty());
    assert_eq!(result.diagnostics.len(), 1);
    let diagnostic = &result.diagnostics[0];
    assert_eq!(diagnostic.code, "PIE-B1000");
    assert_eq!(diagnostic.severity, Severity::Error);
    assert!(text(diagnostic).contains("postgres.table(Text)"));
}

/// tests/test_sql_postgres_metadata.py::test_unsupported_relation_still_produces_pie_b1000
#[test]
fn test_unsupported_relation_still_produces_pie_b1000() {
    let script_ir = compile_ir(&format!("{METADATA_SOURCE}{USER_EMAILS}"));
    let relation = (script_ir.definitions.iter())
        .find_map(|d| match d {
            DefinitionIR::RelationIR(r) => Some(r.clone()),
            _ => None,
        })
        .expect("a relation");
    let unsupported = std::sync::Arc::new(RelationIR {
        projections: vec![],
        ..(*relation).clone()
    });
    let result = postgres(&swapped(&script_ir, &[(rel(&relation), rel(&unsupported))]));
    assert!(result.artifacts.is_empty());
    assert_eq!(codes(&result), ["PIE-B1000"]);
}
