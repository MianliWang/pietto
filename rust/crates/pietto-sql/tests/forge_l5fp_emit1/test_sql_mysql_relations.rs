//! `tests/test_sql_mysql_relations.py` (base `c32efdd`).

use std::sync::Arc;

use pietto_ir::ir::model::{CallIR, ExpressionIR, FieldRefIR, LiteralIR, ScriptIR, StaticValue};
use pietto_sql::sql::model::SqlResult;
use pietto_sql::sql::mysql_render::MYSQL_HINT;

use super::{
    callable, compile_at, mysql, names, rel, relation_named, s, source_named, src, swapped, text,
    with_connector, with_filter_literal, with_first_callee, with_first_projection,
};

const SOURCE: &str = "shape User:\n    email: Text | None\n    age: Int\n    \
deleted_at: Timestamp | None\nsource users: User = mysql.table(\"app.users\")\n";

const SELECTED: &str = "table selected:\n    from users\n    select:\n        email\n";

fn compile(source: &str) -> ScriptIR {
    compile_at(source, "mysql-relations.pietto", false)
}

fn with_users_connector(name: Option<&str>, arguments: Option<Vec<StaticValue>>) -> SqlResult {
    let script_ir = compile(&format!("{SOURCE}{SELECTED}"));
    let source = source_named(&script_ir, "users");
    let bad = with_connector(&source, name, arguments);
    mysql(&swapped(&script_ir, &[(src(&source), src(&bad))]))
}

/// `assert result.artifacts == ()` and exactly one diagnostic, returned as text.
fn single_refusal(result: &SqlResult) -> &str {
    assert!(result.artifacts.is_empty(), "{result:?}");
    assert_eq!(result.diagnostics.len(), 1, "{result:?}");
    text(&result.diagnostics[0])
}

/// tests/test_sql_mysql_relations.py::test_physical_source_name_parts_are_quoted_and_escape_backticks
#[test]
fn test_physical_source_name_parts_are_quoted_and_escape_backticks() {
    let result = with_users_connector(None, Some(vec![s("a`pp.we`ird")]));
    assert!(result.artifacts[0].sql.ends_with("FROM `a``pp`.`we``ird`"));
    assert!(result.diagnostics.is_empty());
}

/// tests/test_sql_mysql_relations.py::test_reserved_alias_is_backtick_quoted
#[test]
fn test_reserved_alias_is_backtick_quoted() {
    let script_ir = compile(&format!("{SOURCE}{SELECTED}"));
    let relation = relation_named(&script_ir, "selected");
    let projection = pietto_ir::ir::model::ProjectionIR {
        name: Some("order".into()),
        ..(*relation.projections[0]).clone()
    };
    let bad = Arc::new(pietto_ir::ir::model::RelationIR {
        projections: vec![Arc::new(projection)],
        ..(*relation).clone()
    });
    let result = mysql(&swapped(&script_ir, &[(rel(&relation), rel(&bad))]));
    assert!(
        (result.artifacts[0].sql)
            .starts_with(&format!("SELECT {MYSQL_HINT}\n    `email` AS `order`\n")),
        "{}",
        result.artifacts[0].sql
    );
}

/// tests/test_sql_mysql_relations.py::test_unsupported_or_invalid_connectors_emit_no_partial_artifact
#[test]
fn test_unsupported_or_invalid_connectors_emit_no_partial_artifact() {
    let x65 = "x".repeat(65);
    let cases: [(Option<&str>, Option<Vec<StaticValue>>); 7] = [
        (Some("postgres.table"), None),
        (None, Some(vec![s("")])),
        (None, Some(vec![s(&x65)])),
        (None, Some(vec![s("bad\0name")])),
        (None, Some(vec![s("a.b.c")])),
        (None, Some(vec![s("app.")])),
        (None, Some(vec![s(&format!("app.{x65}"))])),
    ];
    for (index, (name, arguments)) in cases.into_iter().enumerate() {
        let result = with_users_connector(name, arguments);
        let message = single_refusal(&result);
        assert_eq!(result.diagnostics[0].code, "PIE-B1000", "case {index}");
        assert!(message.contains("selected"), "case {index}: {message}");
    }
}

/// tests/test_sql_mysql_relations.py::test_invalid_projection_expression_emits_no_partial_artifact
#[test]
fn test_invalid_projection_expression_emits_no_partial_artifact() {
    let script_ir = compile(&format!(
        "{SOURCE}table selected:\n    from users\n    select:\n        normalized = lower(email)\n"
    ));
    let relation = relation_named(&script_ir, "selected");
    let bad = with_first_callee(&relation, "unknown", true);
    let result = mysql(&swapped(&script_ir, &[(rel(&relation), rel(&bad))]));
    assert!(single_refusal(&result).contains("Unsupported MySQL function call: unknown"));
}

/// tests/test_sql_mysql_relations.py::test_invalid_literal_emits_no_partial_artifact
#[test]
fn test_invalid_literal_emits_no_partial_artifact() {
    let script_ir = compile(&format!(
        "{SOURCE}table selected:\n    from users\n    where email == \"safe\"\n    select:\n        \
         email\n"
    ));
    let relation = relation_named(&script_ir, "selected");
    let bad = with_filter_literal(&relation, "bad\0value");
    let result = mysql(&swapped(&script_ir, &[(rel(&relation), rel(&bad))]));
    let message = single_refusal(&result);
    assert!(
        message.contains("string literal must not contain NUL"),
        "{message}"
    );
    assert!(!message.contains('\0'));
}

/// tests/test_sql_mysql_relations.py::test_invalid_field_identifier_emits_no_partial_artifact
#[test]
fn test_invalid_field_identifier_emits_no_partial_artifact() {
    let script_ir = compile(&format!("{SOURCE}{SELECTED}"));
    let relation = relation_named(&script_ir, "selected");
    let ExpressionIR::FieldRefIR(field) = &relation.projections[0].expression else {
        panic!("a FieldRefIR")
    };
    let bad_expression = ExpressionIR::FieldRefIR(Arc::new(FieldRefIR {
        name: "x".repeat(65),
        ..(**field).clone()
    }));
    let bad = with_first_projection(&relation, bad_expression);
    let result = mysql(&swapped(&script_ir, &[(rel(&relation), rel(&bad))]));
    assert!(single_refusal(&result).contains("column identifier must not exceed 64 characters"));
}

/// tests/test_sql_mysql_relations.py::test_supported_artifacts_and_diagnostics_preserve_definition_order
#[test]
fn test_supported_artifacts_and_diagnostics_preserve_definition_order() {
    let script_ir = compile(&format!(
        "{SOURCE}table first:\n    from users\n    select:\n        email\n\
         table second:\n    from users\n    select:\n        email\n\
         table third:\n    from users\n    select:\n        deleted_at\n"
    ));
    let second = relation_named(&script_ir, "second");
    let field = second.projections[0].expression.clone();
    let ExpressionIR::FieldRefIR(field_ref) = &field else {
        panic!("a FieldRefIR")
    };
    let bad_expression = ExpressionIR::CallIR(Arc::new(CallIR {
        span: field_ref.span.clone(),
        value_type: field_ref.value_type.clone(),
        callee: "matches".into(),
        callee_symbol: Some(callable("matches")),
        arguments: vec![
            field.clone(),
            ExpressionIR::LiteralIR(Arc::new(LiteralIR {
                span: field_ref.span.clone(),
                value_type: field_ref.value_type.clone(),
                value: s("@"),
            })),
        ],
    }));
    let bad = with_first_projection(&second, bad_expression);
    let result = mysql(&swapped(&script_ir, &[(rel(&second), rel(&bad))]));
    assert_eq!(names(&result), ["first", "third"]);
    assert_eq!(result.diagnostics.len(), 1);
    let message = text(&result.diagnostics[0]);
    assert!(message.contains("second"));
    assert!(message.contains("Unsupported MySQL function call: matches"));
}

/// tests/test_sql_mysql_relations.py::test_mysql_emitter_does_not_run_frontend_or_ir_builder
///
/// INDEX §4 forbid: `emit_mysql_sql` takes only `&ScriptIR` and a flag (no source text, AST
/// arena or semantic model), so parsing, analysis and lowering cannot run inside it
/// (type-enforced); the public half runs here.
#[test]
fn test_mysql_emitter_does_not_run_frontend_or_ir_builder() {
    let script_ir = compile(&format!("{SOURCE}{SELECTED}"));
    let emit: fn(&ScriptIR) -> SqlResult = mysql;
    let result = emit(&script_ir);
    assert_eq!(names(&result), ["selected"]);
    assert!(result.diagnostics.is_empty());
}

/// tests/test_sql_mysql_relations.py::test_unexpected_renderer_errors_remain_visible
///
/// The Python test makes `render_mysql_relation` raise a `TypeError` or `ValueError` and expects
/// it to escape `emit_mysql_sql` (only `MySqlRenderError` becomes a diagnostic). Here a forged
/// QUALIFY relation whose symbol is not in the relation namespace makes the renderer's own
/// `RelationIR.__post_init__` raise a `ValueError`, which escapes as `Err`. The `TypeError` case
/// takes the same `Err(error) => return Err(error)` branch; no input makes the Rust renderer
/// raise one (its type checks are the Rust types').
#[test]
fn test_unexpected_renderer_errors_remain_visible() {
    let script_ir = compile(
        "shape Row:\n    id: Int\n    price: Int\nsource items: Row = mysql.table(\"items\")\n\
         query q:\n    from items\n    select:\n        a = id\n    qualify:\n        \
         row_number() window(order by id) <= 2\n",
    );
    let relation = relation_named(&script_ir, "q");
    assert!(mysql(&script_ir).diagnostics.is_empty());
    let forged = Arc::new(pietto_ir::ir::model::RelationIR {
        symbol: Arc::new(pietto_ir::ir::model::SymbolId {
            namespace: pietto_ir::ir::model::SymbolNamespace::Type,
            name: "q".into(),
        }),
        ..(*relation).clone()
    });
    let error = pietto_sql::sql::mysql::emit_mysql_sql(
        &swapped(&script_ir, &[(rel(&relation), rel(&forged))]),
        false,
    )
    .unwrap_err();
    assert_eq!(
        error.kind,
        pietto_sql::sql::render::SqlErrorKind::ValueError
    );
    assert_eq!(
        error.message,
        "window relation owner must use the relation namespace"
    );
}
