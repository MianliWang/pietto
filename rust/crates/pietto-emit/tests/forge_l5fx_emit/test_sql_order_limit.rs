use std::sync::Arc;

use pietto_ast::ast_nodes::{Ast, CapturedFieldExpr, Expr, NameExpr, Span};
use pietto_emit::_project::project_sql_emission_ast::{Producer, Unit};
use pietto_emit::_project::project_sql_emission_results as resulting;
use pietto_emit::_project::project_sql_emission_verification as verification;

use crate::forge::{block_reads, build_case, cases, map_query, read_with, target_with_producer};
use crate::forge_l5fx_emit::FIXTURE;

/// `ast.NameExpr(span=span, name="a")` and an expression of a class outside
/// `_KNOWN_EXPRESSIONS` (Python subclasses `ast.Expression`; the closed Rust enum's
/// `CapturedFieldExpr` is such a class).
fn name_and_unknown() -> (Ast, Expr, Expr) {
    let span = Span {
        path: None,
        line: 1,
        column: 1,
        end_line: 1,
        end_column: 2,
        occurrence: 0,
    };
    let mut ast = Ast::new();
    let name = ast.push(NameExpr {
        span: span.clone(),
        name: "a".into(),
    });
    let unknown = ast.push(CapturedFieldExpr {
        span,
        capture: "c".into(),
        field: "f".into(),
        ordinal: 0,
    });
    (ast, Expr::NameExpr(name), Expr::CapturedFieldExpr(unknown))
}

/// tests/test_sql_order_limit.py::test_a_membership_right_side_never_short_circuits_the_result_body
#[test]
fn test_a_membership_right_side_never_short_circuits_the_result_body() {
    for (id, calls) in cases(
        FIXTURE,
        "test_sql_order_limit",
        "test_a_membership_right_side_never_short_circuits_the_result_body",
    ) {
        let case = build_case(&calls[0]);
        let artifact = case.artifact();
        let query = &artifact.ast;
        let results: Vec<_> = (case.units().into_iter())
            .filter_map(|u| match u {
                Unit::Result(r) => Some(r),
                _ => None,
            })
            .collect();
        assert_eq!(results.len(), 1, "{id}");
        let result = &results[0];
        let reads = block_reads(query);
        assert_eq!(reads.len(), 1, "{id}");
        let read = &reads[0];
        assert!(read.kind == "exists" && read.predicate.is_some(), "{id}");
        assert!(
            read.target.producer == Producer::Unit(Unit::Result(result.clone())),
            "{id}"
        );
        // Control (not in Python): the same read rebuilt unchanged still verifies, so the
        // refusal below is the producer's, not the rebuilt ancestors'.
        let copied = map_query(query, &|old, r| {
            Arc::ptr_eq(old, read).then(|| read_with(r, None, None, None, None))
        });
        assert!(
            verification::verify_row_query(&case.ast, &artifact.request, &copied, None),
            "{id}"
        );
        let short = Producer::Unit(Unit::Row(result.scan.body.clone()));
        let forged = map_query(query, &|old, r| {
            Arc::ptr_eq(old, read).then(|| {
                read_with(
                    r,
                    Some(target_with_producer(&r.target, short.clone())),
                    None,
                    None,
                    None,
                )
            })
        });
        assert!(
            !verification::verify_row_query(&case.ast, &artifact.request, &forged, None),
            "{id}"
        );
        assert!(
            verification::verify_row_query(&case.ast, &artifact.request, query, None),
            "{id}"
        );
    }
}

/// tests/test_sql_order_limit.py::test_unknown_order_expression_builder_comparison_fails_closed
#[test]
fn test_unknown_order_expression_builder_comparison_fails_closed() {
    let (ast, name, unknown) = name_and_unknown();
    let raised =
        std::panic::catch_unwind(|| resulting::_same_order_expression(&ast, name, unknown))
            .expect_err("ValueError");
    let message = (raised.downcast_ref::<String>().cloned())
        .or_else(|| raised.downcast_ref::<&str>().map(|s| (*s).to_owned()))
        .unwrap_or_default();
    assert!(
        message.starts_with("ValueError: ") && message.contains("Unknown ORDER expression"),
        "{message}"
    );
}

/// tests/test_sql_order_limit.py::test_unknown_order_expression_verifier_comparison_fails_closed
#[test]
fn test_unknown_order_expression_verifier_comparison_fails_closed() {
    let (ast, name, unknown) = name_and_unknown();
    assert_eq!(
        verification::_same_order_expression(&ast, unknown, name),
        Err("Unknown ORDER expression")
    );
}
