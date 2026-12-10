//! `is_mysql_double` over a node that two parents share, as an IR built by cloning an `Arc`
//! holds: it decides each node once, by identity, and skips a decided node it meets again.
//!
//! A deep Float expression is decided on an explicit stack (ported from
//! `tests/test_sql_mysql_expressions.py`'s
//! `test_mysql_round_float_decides_a_deep_float_expression_without_recursion`): one more `+`
//! level than CPython's default recursion limit over a DOUBLE field stays a DOUBLE, and over an
//! exact Float literal is inexact arithmetic. The one-level nodes are the 0.2.3 oracle's IR.

use std::sync::Arc;

use pietto_ir::ir::model::{BinaryIR, DefinitionIR, ExpressionIR};
use pietto_ir::oracle_codec::{dec_ScriptIR, expr, lookup, parse};
use pietto_sql::sql::mysql_expressions::{has_inexact_float_arithmetic, is_mysql_double};

#[test]
fn a_float_sum_of_one_shared_field_is_a_double() {
    let field = crate::oracle_expressions::dump_text()
        .lines()
        .filter_map(|line| lookup(&parse(line), "ir").map(dec_ScriptIR))
        .flat_map(|script| script.definitions)
        .filter_map(|definition| match definition {
            DefinitionIR::RelationIR(relation) => Some(relation),
            _ => None,
        })
        .flat_map(|relation| relation.projections.clone())
        .map(|projection| projection.expression.clone())
        .find(|expression| {
            matches!(expression, ExpressionIR::FieldRefIR(field)
                if field.value_type.canonical_name == "Float")
        })
        .expect("a Float field in the edge dump");
    let ExpressionIR::FieldRefIR(reference) = &field else {
        unreachable!()
    };
    let sum = |right: ExpressionIR| {
        ExpressionIR::BinaryIR(Arc::new(BinaryIR {
            span: reference.span.clone(),
            value_type: reference.value_type.clone(),
            left: field.clone(),
            operator: "+".to_owned(),
            right,
        }))
    };
    // The same field read twice by one node, and two equal fields: one answer.
    assert!(is_mysql_double(&sum(field.clone())));
    assert!(is_mysql_double(&sum(ExpressionIR::FieldRefIR(Arc::new(
        (**reference).clone()
    )))));
}

/// `BinaryIR(left=ratio: Float, operator="+", right=0.5)`
const OVER_A_FIELD: &str = r#"{"$": "BinaryIR", "left": {"$": "FieldRefIR", "field": null, "name": "ratio", "qualifier": [], "span": {"$": "SourceSpan", "column": 1, "end_column": 2, "end_line": 1, "line": 1, "path": "mysql-expressions.pietto"}, "value_type": {"$": "TypeRefIR", "canonical_kind": "builtin", "canonical_name": "Float", "canonical_symbol": {"$": "SymbolId", "name": "Float", "namespace": "type"}, "declared_name": "Float", "kind": "builtin", "nullability": "nullable", "symbol": {"$": "SymbolId", "name": "Float", "namespace": "type"}}}, "operator": "+", "right": {"$": "LiteralIR", "span": {"$": "SourceSpan", "column": 1, "end_column": 2, "end_line": 1, "line": 1, "path": "mysql-expressions.pietto"}, "value": 0.5, "value_type": {"$": "TypeRefIR", "canonical_kind": "builtin", "canonical_name": "Float", "canonical_symbol": null, "declared_name": "Float", "kind": "builtin", "nullability": "non_null", "symbol": null}}, "span": {"$": "SourceSpan", "column": 1, "end_column": 2, "end_line": 1, "line": 1, "path": "mysql-expressions.pietto"}, "value_type": {"$": "TypeRefIR", "canonical_kind": "builtin", "canonical_name": "Float", "canonical_symbol": {"$": "SymbolId", "name": "Float", "namespace": "type"}, "declared_name": "Float", "kind": "builtin", "nullability": "nullable", "symbol": {"$": "SymbolId", "name": "Float", "namespace": "type"}}}"#;
/// `BinaryIR(left=0.5, operator="+", right=0.5)`
const OVER_A_LITERAL: &str = r#"{"$": "BinaryIR", "left": {"$": "LiteralIR", "span": {"$": "SourceSpan", "column": 1, "end_column": 2, "end_line": 1, "line": 1, "path": "mysql-expressions.pietto"}, "value": 0.5, "value_type": {"$": "TypeRefIR", "canonical_kind": "builtin", "canonical_name": "Float", "canonical_symbol": null, "declared_name": "Float", "kind": "builtin", "nullability": "non_null", "symbol": null}}, "operator": "+", "right": {"$": "LiteralIR", "span": {"$": "SourceSpan", "column": 1, "end_column": 2, "end_line": 1, "line": 1, "path": "mysql-expressions.pietto"}, "value": 0.5, "value_type": {"$": "TypeRefIR", "canonical_kind": "builtin", "canonical_name": "Float", "canonical_symbol": null, "declared_name": "Float", "kind": "builtin", "nullability": "non_null", "symbol": null}}, "span": {"$": "SourceSpan", "column": 1, "end_column": 2, "end_line": 1, "line": 1, "path": "mysql-expressions.pietto"}, "value_type": {"$": "TypeRefIR", "canonical_kind": "builtin", "canonical_name": "Float", "canonical_symbol": {"$": "SymbolId", "name": "Float", "namespace": "type"}, "declared_name": "Float", "kind": "builtin", "nullability": "nullable", "symbol": {"$": "SymbolId", "name": "Float", "namespace": "type"}}}"#;

#[test]
fn a_deep_float_expression_is_decided_without_recursion() {
    for (one_level, inexact) in [(OVER_A_FIELD, false), (OVER_A_LITERAL, true)] {
        let ExpressionIR::BinaryIR(node) = expr(&parse(one_level)) else {
            panic!("not a BinaryIR");
        };
        let mut value = node.left.clone();
        for _ in 0..1010 {
            value = ExpressionIR::BinaryIR(Arc::new(BinaryIR {
                left: value,
                ..(*node).clone()
            }));
        }
        assert_eq!(is_mysql_double(&value), !inexact);
        assert_eq!(has_inexact_float_arithmetic(&value), inexact);
    }
}
