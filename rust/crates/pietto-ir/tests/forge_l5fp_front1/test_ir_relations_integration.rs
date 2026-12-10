use std::sync::Arc;

use pietto_ast::ast_nodes::Definition;
use pietto_diag::errors::{Severity, StrOrPath};
use pietto_ir::ir::builder::build_ir;
use pietto_ir::ir::model::{DefinitionIR, ExpressionIR, RelationIR};
use pietto_semantic::py::TableDefOrQueryDef;
use pietto_semantic::semantic::analyzer::analyze;
use pyvalue::PyStr;

const PIPELINE_SOURCE: &str = "type Email = Text\nconstraint valid_flag(x: Bool) -> Bool:\n    return x\n\
shape User:\n    id: UUID\n    email: Text | None\n    deleted_at: Timestamp | None\n\
derive copy_email(x: Text) -> Text:\n    return x\nsource users: User = postgres.table(\"public.users\")\n\
table active_users:\n    from users\n    where deleted_at is None\n    select:\n        email\n\
\x20       email_norm = lower(trim(email))\n        id\nquery active_user_emails:\n    from active_users\n\
\x20   select:\n        id\n        email_norm\n        email\n";

/// `_compile(PIPELINE_SOURCE)` at `relations-integration.pietto`.
fn compile() -> (
    pietto_ast::ast_nodes::Ast,
    pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::Script>,
    Arc<pietto_semantic::semantic::model::SemanticModel>,
) {
    let path = PyStr::from("relations-integration.pietto");
    let parsed =
        pietto_syntax::parser_api::parse_source(PIPELINE_SOURCE, Some(StrOrPath::Str(&path)));
    assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
    let mut ast = parsed.nodes;
    let script = parsed.ast.expect("a script");
    let semantic = analyze(&mut ast, script, None);
    assert!(
        semantic
            .diagnostics
            .iter()
            .all(|item| item.severity != Severity::Error)
    );
    (
        ast,
        semantic.script.unwrap_or(script),
        semantic.model.clone(),
    )
}

/// tests/test_ir_relations_integration.py::test_relation_filter_and_public_graph_are_frontend_independent_and_frozen
///
/// Frontend independence and deep freezing are type-enforced: the IR graph is `Arc`-shared
/// plain data of `pietto_ir::ir::model` (no `pietto_ast` node, parser context or token in any
/// field, no interior mutability), so no value can be assigned through it.
#[test]
fn test_relation_filter_and_public_graph_are_frontend_independent_and_frozen() {
    let (ast, script, model) = compile();
    let ir = build_ir(&ast, script, &model).unwrap_or_else(|_| panic!("build_ir raised"));
    let table: Arc<RelationIR> = ir
        .ir
        .as_ref()
        .expect("IR")
        .definitions
        .iter()
        .find_map(|item| match item {
            DefinitionIR::RelationIR(relation) if relation.name == "active_users" => {
                Some(relation.clone())
            }
            _ => None,
        })
        .expect("active_users");
    let filter = table.filter.as_ref().expect("a filter");
    let ExpressionIR::IsNullIR(is_null) = &filter.expression else {
        panic!("an IsNullIR filter");
    };
    assert!(matches!(is_null.value, ExpressionIR::FieldRefIR(_)));
}

/// tests/test_ir_relations_integration.py::test_missing_query_schema_reports_deterministic_pie_i1000
#[test]
fn test_missing_query_schema_reports_deterministic_pie_i1000() {
    let (ast, script, model) = compile();
    let query = ast
        .get(script)
        .definitions
        .iter()
        .find_map(|item| match item {
            Definition::QueryDef(query) => Some(*query),
            _ => None,
        })
        .expect("a query");
    let mut incomplete = (*model).clone();
    assert!(
        incomplete
            .relation_row_schemas
            .shift_remove(&TableDefOrQueryDef::QueryDef(query))
            .is_some()
    );
    let incomplete = Arc::new(incomplete);
    let first = build_ir(&ast, script, &incomplete).unwrap_or_else(|_| panic!("build_ir raised"));
    let second = build_ir(&ast, script, &incomplete).unwrap_or_else(|_| panic!("build_ir raised"));
    assert_eq!(first, second);
    assert!(first.ir.is_none());
    let line = i64::from(ast.get(query).span.line);
    let actual: Vec<_> = first
        .diagnostics
        .iter()
        .map(|item| {
            (
                item.code.to_string(),
                item.severity,
                item.location.path.clone(),
                item.location.line,
                item.message.clone(),
            )
        })
        .collect();
    assert_eq!(actual.len(), 1, "{actual:?}");
    let (code, severity, path, at, message) = &actual[0];
    assert_eq!(
        (code.as_str(), *severity, *at),
        ("PIE-I1000", Severity::Error, line)
    );
    assert_eq!(
        path.as_ref().and_then(PyStr::as_str),
        Some("relations-integration.pietto")
    );
    assert_eq!(
        message.as_str(),
        Some("Missing semantic fact required for IR lowering: relation row schema")
    );
}
