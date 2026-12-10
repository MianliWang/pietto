//! tests/test_ir_relations.py (base `c32efdd`).

use std::sync::Arc;

use pietto_ast::ast_nodes::{Definition, FunctionDef};
use pietto_ir::ir::builder::_lower_definition;
use pietto_ir::ir::lowering::LoweringError;

use crate::forge_l5fp_qbir2::common::{analyzed, missing_fact, relation, triples};

const SOURCE: &str = "shape User:\n    id: UUID\n    email: Text | None\n    deleted_at: Timestamp | None\n\
source users: User = postgres.table(\"public.users\")\n";

/// tests/test_ir_relations.py::test_missing_relation_semantic_fact_returns_pie_i1000
#[test]
fn test_missing_relation_semantic_fact_returns_pie_i1000() {
    let built = analyzed(
        &format!("{SOURCE}table projected:\n    from users\n    select:\n        email\n"),
        None,
    );
    for (field_name, expected_fact) in [
        ("from_resolutions", "resolved relation input"),
        ("relation_row_schemas", "relation row schema"),
        ("expression_value_types", "expression value type"),
    ] {
        let mut incomplete = built.model();
        match field_name {
            "from_resolutions" => incomplete.from_resolutions.clear(),
            "relation_row_schemas" => incomplete.relation_row_schemas.clear(),
            _ => incomplete.expression_value_types.clear(),
        }
        let result = built.build_with(incomplete);
        assert!(result.ir.is_none(), "{field_name}");
        assert_eq!(
            triples(&result.diagnostics),
            missing_fact(expected_fact),
            "{field_name}"
        );
    }
}

/// tests/test_ir_relations.py::test_relation_ir_is_frozen_and_frontend_independent
///
/// Type-enforced (Q1): the relation, its source, filter, projections and row schema are each
/// `Arc<T>` with no interior mutability; `ir/model.rs` names no `pietto_ast` node handle.
#[test]
fn test_relation_ir_is_frozen_and_frontend_independent() {
    let built = analyzed(
        &format!(
            "{SOURCE}table active:\n    from users\n    where deleted_at is None\n    select:\n        email\n"
        ),
        None,
    );
    let active = relation(&built.ir(), "active");
    assert!(active.filter.is_some());
    assert_eq!(active.projections[0].name.as_deref(), Some("email"));
    assert_eq!(active.row_schema.fields[0].name, "email");
}

/// tests/test_ir_relations.py::test_unknown_definition_has_missing_semantic_fact_failure
///
/// Python lowers a `Node` subclass the builder does not know; Rust's `Definition` is a closed
/// enum, so the unknown kind is a variant outside `_KNOWN_DEFINITIONS` (`FunctionDef`, built
/// here from a parsed derive's parts), which fails as the same missing fact at that node.
#[test]
fn test_unknown_definition_has_missing_semantic_fact_failure() {
    let mut built = analyzed(
        "derive identity(value: Text) -> Text:\n    return value\n",
        None,
    );
    let Some(Definition::DeriveDef(derive)) = built.definitions().first().copied() else {
        panic!("a derive");
    };
    let derive = built.ast.get(derive).clone();
    let unknown = built.ast.push(FunctionDef {
        span: derive.span.clone(),
        name: derive.name.clone(),
        parameters: derive.parameters.clone(),
        return_type: derive.return_type,
        body: derive.body,
    });
    let Err(LoweringError::Missing(raised)) = _lower_definition(
        &built.ast,
        Definition::FunctionDef(unknown),
        &Arc::new(built.model()),
    ) else {
        panic!("not a missing semantic fact");
    };
    assert_eq!(raised.node, unknown.raw());
    assert_eq!(
        missing_fact(&raised.message)[0].2,
        "Missing semantic fact required for IR lowering: supported definition"
    );
}
