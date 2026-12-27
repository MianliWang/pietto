//! `tests/test_sql_window_value_navigation.py` (base `c32efdd`).

use std::sync::Arc;

use pietto_ast::ast_nodes::{Ast, Definition, Expr, Id, WindowExpr};
use pietto_semantic::semantic::analyzer::analyze;
use pietto_semantic::semantic::model::SemanticResult;
use pietto_semantic::semantic::window_semantics::{WindowNthDirection, WindowNullTreatment};

use crate::{assert_py_err, replace};

/// py: `_analysis(call)`: the analysis, the arena and the query's first select expression.
fn analysis(call: &str) -> (Arc<SemanticResult>, Ast, Id<WindowExpr>) {
    let source = format!(
        "shape Row:\n    id: Int\n    value: Int | None\n    category: Text | None\n    row_key = unique(id)\nsource rows: Row = \
         postgres.table(\"rows\")\nquery result:\n    from rows\n    select:\n        result = {call} window(order by id)\n"
    );
    let parsed = pietto_syntax::parser_api::parse_source(&source, None);
    assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
    let mut ast = parsed.nodes;
    let script = parsed.ast.expect("a script");
    let Some(Definition::QueryDef(relation)) = ast.get(script).definitions.last().copied() else {
        panic!("a query")
    };
    let Expr::WindowExpr(expression) = ast.get(ast.get(relation).select_items[0]).expression else {
        panic!("a window expression")
    };
    let result = analyze(&mut ast, script, None);
    (result, ast, expression)
}

/// tests/test_sql_window_value_navigation.py::test_omitted_and_explicit_defaults_are_effectively_equal_but_authored_distinct
///
/// Two forgeries are type-enforced in their Python form: an `Id` carries no arena, so the omitted
/// analysis's specification (whose argument ids coincide) grafts as this arena's own value, and
/// an equal copy of the window's value type is the same value (`is` is `==`). Arguments of
/// another use and a different value type stand in for them.
#[test]
fn test_omitted_and_explicit_defaults_are_effectively_equal_but_authored_distinct() {
    let (omitted, _, omitted_expression) = analysis("nth_value(value, 2)");
    let (explicit, ast, explicit_expression) =
        analysis("nth_value(value, 2) from first respect nulls");
    assert!(omitted.diagnostics.is_empty() && explicit.diagnostics.is_empty());
    let omitted_analysis = &omitted.model.window_expression_analyses[&omitted_expression];
    let explicit_analysis = &explicit.model.window_expression_analyses[&explicit_expression];
    let omitted_fact = omitted_analysis
        .frame_value_fact
        .as_ref()
        .expect("a frame-value fact");
    let explicit_fact = explicit_analysis
        .frame_value_fact
        .as_ref()
        .expect("a frame-value fact");
    for fact in [omitted_fact, explicit_fact] {
        assert_eq!(
            fact.modifiers.null_treatment,
            Some(WindowNullTreatment::RespectNulls)
        );
        assert_eq!(
            fact.modifiers.nth_direction,
            Some(WindowNthDirection::FromFirst)
        );
    }
    assert!(omitted_fact.modifiers.authored_null_treatment.is_none());
    assert!(omitted_fact.modifiers.authored_nth_direction.is_none());
    assert!(explicit_fact.modifiers.authored_null_treatment.is_some());
    assert!(explicit_fact.modifiers.authored_nth_direction.is_some());
    explicit
        .model
        .__post_init__(&ast)
        .expect("the analysed model");
    assert_py_err!(
        replace!((**explicit_fact), modifiers = Arc::clone(&omitted_fact.modifiers); &ast),
        ValueError,
        "exact window use|exact authorship"
    );
    // The omitted analysis's specification names the same argument ids in its own arena, so its
    // graft is this arena's value; arguments of another use stand in for Python's tuple identity.
    let mut validated = (*omitted_analysis.validated_specification).clone();
    validated.argument_expressions.reverse();
    assert_py_err!(
        replace!((**explicit_analysis), validated_specification = Arc::new(validated); &ast),
        ValueError,
        "exact window use|exact authorship"
    );
    let mut analyses = explicit.model.window_expression_analyses.clone();
    analyses.insert(explicit_expression, Arc::clone(omitted_analysis));
    assert_py_err!(
        replace!((*explicit.model), window_expression_analyses = analyses; &ast),
        ValueError,
        "exact source use|exact key"
    );
    let key = Expr::WindowExpr(explicit_expression);
    let own = explicit.model.expression_value_types[&key].clone();
    let other = explicit
        .model
        .expression_value_types
        .values()
        .find(|item| **item != own)
        .expect("another type")
        .clone();
    let mut forged_value_types = explicit.model.expression_value_types.clone();
    forged_value_types.insert(key, other);
    assert_py_err!(
        replace!((*explicit.model), expression_value_types = forged_value_types; &ast),
        ValueError,
        "exact result type"
    );
}
