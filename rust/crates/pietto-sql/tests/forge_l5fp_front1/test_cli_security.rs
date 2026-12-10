use std::sync::Arc;

use pietto_ir::ir::model::{ConnectorIR, DefinitionIR, ScriptIR, SourceIR, StaticValue};
use pietto_sql::sql::render::{SqlErrorKind, quote_identifier, render_literal};

use super::{assert_fails_closed, compile};

const SOURCE: &str = "shape User:\n    email: Text\nsource users: User = postgres.table(\"users\")\n\
                      table user_emails:\n    from users\n    select:\n        email\n";

/// tests/test_cli_security.py::test_psec_004_nul_is_rejected_and_public_backend_reports_pie_b1000
#[test]
fn test_psec_004_nul_is_rejected_and_public_backend_reports_pie_b1000() {
    let error = quote_identifier("bad\0name").unwrap_err();
    assert_eq!(error.kind, SqlErrorKind::ValueError);
    assert!(
        error.message.contains("identifiers must not contain NUL"),
        "{error:?}"
    );
    let error = render_literal(&StaticValue::Str("bad\0value".to_owned())).unwrap_err();
    assert_eq!(error.kind, SqlErrorKind::ValueError);
    assert!(
        error
            .message
            .contains("string literals must not contain NUL"),
        "{error:?}"
    );

    let script_ir = compile(SOURCE);
    let source = (script_ir.definitions.iter())
        .find_map(|d| match d {
            DefinitionIR::SourceIR(s) => Some(s.clone()),
            _ => None,
        })
        .expect("a source");
    let bad_source = Arc::new(SourceIR {
        connector: Arc::new(ConnectorIR {
            arguments: vec![StaticValue::Str("bad\0table".to_owned())],
            ..(*source.connector).clone()
        }),
        ..(*source).clone()
    });
    let result = pietto_sql::sql::postgres::emit_postgres_sql(&ScriptIR {
        definitions: (script_ir.definitions.iter())
            .map(|d| match d {
                DefinitionIR::SourceIR(s) if Arc::ptr_eq(s, &source) => {
                    DefinitionIR::SourceIR(bad_source.clone())
                }
                other => other.clone(),
            })
            .collect(),
    });
    assert_fails_closed(&result, "NUL table name");
    assert!(
        !result.diagnostics[0]
            .message
            .contains(&pyvalue::PyStr::from("\0"))
    );
}
