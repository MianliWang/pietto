//! `tests/test_semantic_core_scalar_expression_semantics.py`: NULL
//! arithmetic diagnostics. The nested test's `_infer` counter and its
//! forbidden `_has_own_error` replay (inject) have no Rust seam (Q2); its
//! diagnostics at every depth are ported.

use std::sync::Arc;

use pietto_ast::ast_nodes::{Definition, Expr};
use pietto_diag::errors::Diagnostic;
use pietto_semantic::_builtin_shadows::ShadowScope;
use pietto_semantic::semantic::expressions::null_arithmetic_argument_diagnostics;
use pietto_semantic::semantic::model::RowSchema;
use pyvalue::PyStr;

use crate::forge;
use crate::forge_l5fp_sem1::common::message;

fn source(value: &str) -> String {
    format!(
        "shape Row:\n    d: Decimal(10, 2)\nsource rows: Row = postgres.table(\"rows\")\ntable selected:\n    from rows\n    select:\n        v = count({value})\n"
    )
}

/// tests/test_semantic_core_scalar_expression_semantics.py::test_nested_null_arithmetic_errors_need_no_semantic_replay
#[test]
fn test_nested_null_arithmetic_errors_need_no_semantic_replay() {
    for depth in [0, 4, 8, 16] {
        let mut value = "trim(None / d)".to_owned();
        for _ in 0..depth {
            value = format!("trim((None / d) if ({value} is None) else d / 2)");
        }
        let source = source(&value);
        let (_, _, result) = forge::analyze(&source, "core.pietto");
        let line = source.lines().last().unwrap();
        let expected: Vec<_> = (line.match_indices("trim("))
            .map(|(column, _)| {
                (
                    "PIE-S2104".to_owned(),
                    "Invalid argument type for function trim at position 1: expected Text, got Decimal"
                        .to_owned(),
                    7,
                    i64::try_from(column + 1).unwrap(),
                )
            })
            .collect();
        assert_eq!(expected.len(), depth + 1);
        let located: Vec<(String, String, i64, i64)> = result
            .diagnostics
            .iter()
            .map(|d| {
                (
                    d.code.clone(),
                    message(d),
                    d.location.line,
                    d.location.column,
                )
            })
            .collect();
        assert_eq!(located, expected, "depth {depth}");
    }
}

/// tests/test_semantic_core_scalar_expression_semantics.py::test_null_arithmetic_fact_requires_the_reported_diagnostic
#[test]
fn test_null_arithmetic_fact_requires_the_reported_diagnostic() {
    let (ast, script, result) = forge::analyze(&source("trim(None / d)"), "core.pietto");
    let Some(Definition::TableDef(table)) = ast.get(script).definitions.last().copied() else {
        panic!("a table")
    };
    let Expr::CallExpr(count) = ast.get(ast.get(table).select_items[0]).expression else {
        panic!("count(...)")
    };
    let actual = result.diagnostics.clone();
    assert!(actual.len() == 1 && actual[0].code == "PIE-S2104");
    let unrelated = Arc::new(Diagnostic {
        message: PyStr::from("Unrelated scalar error"),
        ..(*actual[0]).clone()
    });
    let argument = ast.get(count).arguments[0];
    for (reported, expected) in [
        (vec![], vec![]),
        (vec![unrelated], vec![]),
        (actual.clone(), actual.clone()),
        (vec![], vec![]),
    ] {
        let found = null_arithmetic_argument_diagnostics(
            &ast,
            &ShadowScope::default(),
            argument,
            &RowSchema::default(),
            &result.model.expression_value_types,
            None,
            None,
            &reported,
        );
        assert_eq!(found, expected);
    }
}
