//! tests/test_ir_expressions.py (base `c32efdd`).

use std::sync::Arc;

use pietto_ast::ast_nodes::{Definition, Expr};
use pietto_ir::ir::lowering::lower_expr;
use pietto_ir::ir::model::{ExpressionIR, ExpressionLoweringResult};
use pietto_semantic::semantic::model::SemanticModel;

use crate::forge_l5fp_qbir2::common::{Analyzed, analyzed, missing_fact, triples};

const SOURCE: &str = "shape User:\n    email: Text | None\n    count: Int\n\
source users: User = postgres.table(\"public.users\")\n";

/// `_table_expression`: the first select item of the script's table.
fn table_expression(built: &Analyzed) -> Expr {
    let table = (built.definitions().iter())
        .find_map(|d| match *d {
            Definition::TableDef(id) => Some(id),
            _ => None,
        })
        .expect("a table");
    built
        .ast
        .get(built.ast.get(table).select_items[0])
        .expression
}

fn lower(
    built: &Analyzed,
    expression: Expr,
    model: SemanticModel,
) -> Arc<ExpressionLoweringResult> {
    lower_expr(
        &built.ast,
        expression,
        &Arc::new(model),
        None,
        None,
        None,
        None,
        None,
        None,
    )
    .unwrap_or_else(|error| panic!("lower_expr raised: {error:?}"))
}

/// tests/test_ir_expressions.py::test_missing_expression_value_type_returns_pie_i1000
#[test]
fn test_missing_expression_value_type_returns_pie_i1000() {
    let built = analyzed(
        &format!("{SOURCE}table projected:\n    from users\n    select:\n        email\n"),
        None,
    );
    let mut incomplete = built.model();
    incomplete.expression_value_types.clear();
    let result = lower(&built, table_expression(&built), incomplete);
    assert!(result.expression.is_none());
    assert_eq!(
        triples(&result.diagnostics),
        missing_fact("expression value type")
    );
}

/// tests/test_ir_expressions.py::test_expression_ir_models_and_result_are_frozen
///
/// Type-enforced (Q1): `lower_expr` returns `Arc<ExpressionLoweringResult>` and each
/// `ExpressionIR` variant holds an `Arc<T>`, none with interior mutability, so neither
/// `result.diagnostics = ()` nor `result.expression.span = ...` can compile.
#[test]
fn test_expression_ir_models_and_result_are_frozen() {
    let built = analyzed(
        &format!("{SOURCE}table projected:\n    from users\n    select:\n        email\n"),
        None,
    );
    let result = lower(&built, table_expression(&built), built.model());
    let ExpressionLoweringResult {
        expression: Some(ExpressionIR::FieldRefIR(field)),
        diagnostics,
    } = &*result
    else {
        panic!("a field reference");
    };
    assert!(diagnostics.is_empty());
    assert_eq!(field.name, "email");
}
