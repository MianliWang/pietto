use pietto_ast::ast_nodes::Expr;
use pietto_semantic::semantic::analyzer::analyze;
use pietto_semantic::semantic::window_semantics::AggregateWindowAnalysis;

use crate::assert_py_err;

/// tests/test_semantic_window_aggregate.py::test_aggregate_window_keeps_result_type_and_hidden_qualify_in_their_exact_maps
///
/// Python's `is` between the value-type map entry and the fact's result type is `==` here
/// (shared `Arc` values; identity implies equality).
#[test]
fn test_aggregate_window_keeps_result_type_and_hidden_qualify_in_their_exact_maps() {
    let parsed = pietto_syntax::parser_api::parse_source(
        "shape Row:\n    id: Int\nsource rows: Row = postgres.table(\"rows\")\ntable totals:\n    \
         from rows\n    select:\n        id\n    qualify:\n        \
         sum(id) window(order by id rows between 1 preceding and current row) > 0\n",
        None,
    );
    assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
    let mut ast = parsed.nodes;
    let checked = analyze(&mut ast, parsed.ast.expect("a script"), None);
    assert!(checked.diagnostics.is_empty(), "{:?}", checked.diagnostics);
    let (expression, analysis) = checked
        .model
        .aggregate_window_analyses
        .first()
        .expect("an aggregate window");
    let result_type = analysis.semantic_fact.result.value_type.as_ref();
    assert!(result_type.is_some());
    assert_eq!(
        checked
            .model
            .expression_value_types
            .get(&Expr::WindowExpr(*expression)),
        result_type
    );
    assert!(checked.model.window_expression_analyses.is_empty());
    let forged = AggregateWindowAnalysis {
        order_binding_fact: None,
        ..(**analysis).clone()
    };
    assert_py_err!(forged.__post_init__(&ast), ValueError, "resolved order");
}
