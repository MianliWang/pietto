//! `tests/test_project_row_expression_type_nullability_adapter.py`: the row-schema expression
//! walk refuses an expression class it does not know.
//!
//! Python subclasses `ast.Expression`; Rust's `Expr` is a closed enum, so the forged value is the
//! one real expression class outside `row_expression_schema::_KNOWN_EXPRESSIONS`, a
//! `CollectRelationExpr` (the bare relation an aggregate generator collects).

use pietto_ast::ast_nodes::{Ast, CollectRelationExpr, Expr, Span};
use pietto_project_core::_project::row_expression_schema::{
    _child_expressions, _contains_semantic_aggregate,
};

use crate::forge::py_panic;

/// `UnknownExpression(span=Span(path=None, line=1, column=1, end_line=1, end_column=2))`.
pub(super) fn unknown_expression(ast: &mut Ast) -> Expr {
    Expr::CollectRelationExpr(ast.push(CollectRelationExpr {
        span: Span {
            path: None,
            line: 1,
            column: 1,
            end_line: 1,
            end_column: 2,
            occurrence: 0,
        },
        relation_name: "orders".to_owned(),
    }))
}

/// tests/test_project_row_expression_type_nullability_adapter.py::test_unknown_row_schema_aggregate_detection_fails_closed
#[test]
fn test_unknown_row_schema_aggregate_detection_fails_closed() {
    let mut ast = Ast::new();
    let expression = unknown_expression(&mut ast);
    assert_py_err!(
        py_panic(|| _contains_semantic_aggregate(&ast, expression)),
        ValueError,
        "Unsupported expression"
    );
}

/// tests/test_project_row_expression_type_nullability_adapter.py::test_unknown_row_schema_children_fail_closed
#[test]
fn test_unknown_row_schema_children_fail_closed() {
    let mut ast = Ast::new();
    let expression = unknown_expression(&mut ast);
    assert_py_err!(
        py_panic(|| _child_expressions(&ast, expression)),
        ValueError,
        "Unsupported expression"
    );
}
