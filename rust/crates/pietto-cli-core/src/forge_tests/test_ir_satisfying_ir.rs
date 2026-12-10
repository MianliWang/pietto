//! `tests/test_ir_satisfying_ir.py` (base `c32efdd`).

use pietto_ir::ir::model::{DefinitionIR, ExpressionIR, StaticValue};

use super::{SEMANTIC, json, run, s, scratch, write};

const SOURCE_PREFIX: &str = "shape Order:\n    region: Text\n    amount: Int\n\
                             source orders: Order = postgres.table(\"orders\")\n";

/// `_valid_satisfying_source()` (`total_amount > 1000`) or `_invalid_satisfying_source()`
/// (`missing > 1000`).
fn satisfying_source(having: &str) -> String {
    format!(
        "{SOURCE_PREFIX}table revenue:\n    from orders\n    group by:\n        region\n    \
         select:\n        region\n        total_amount = sum(amount)\n    having:\n        \
         {having} > 1000\n"
    )
}

/// tests/test_ir_satisfying_ir.py::test_result_predicate_ir_is_frozen_and_frontend_independent
///
/// Frozen and frontend-independent are type-enforced: a relation holds its predicate as an
/// `Arc<ResultPredicateIR>`, which no assignment can reach (the `compile_fail` doctest on
/// `crate::ForgeWitnesses`), and its fields are an `ExpressionIR` and an
/// `Arc<SourceSpan>`, no `pietto_ast` node or token. The predicate the IR builds for
/// `sum(amount) > 1000` (`_amount_sum_gt_1000()`) is an expression.
#[test]
fn test_result_predicate_ir_is_frozen_and_frontend_independent() {
    let parsed = pietto_syntax::parser_api::parse_source(&satisfying_source("total_amount"), None);
    let mut nodes = parsed.nodes;
    let script = parsed.ast.expect("an AST");
    let semantic = pietto_semantic::semantic::analyzer::analyze(&mut nodes, script, None);
    let lowered = pietto_ir::ir::builder::build_ir(
        &nodes,
        semantic.script.unwrap_or(script),
        &semantic.model,
    )
    .expect("IR lowering");
    let ir = lowered.ir.as_ref().expect("IR");
    let predicate = (ir.definitions.iter())
        .find_map(|d| match d {
            DefinitionIR::RelationIR(r) if r.name == "revenue" => r.result_predicate.clone(),
            _ => None,
        })
        .expect("a result predicate");
    let ExpressionIR::ComparisonIR(comparison) = &predicate.expression else {
        panic!("{:?}", predicate.expression)
    };
    assert_eq!(comparison.operator, ">");
    let ExpressionIR::AggregateCallIR(sum) = &comparison.left else {
        panic!("{:?}", comparison.left)
    };
    assert_eq!(sum.function, "sum");
    let ExpressionIR::LiteralIR(bound) = &comparison.right else {
        panic!("{:?}", comparison.right)
    };
    assert_eq!(bound.value, StaticValue::Int(1000));
}

/// tests/test_ir_satisfying_ir.py::test_emit_sql_text_invalid_satisfying_still_fails_before_ir_and_sql
#[test]
fn test_emit_sql_text_invalid_satisfying_still_fails_before_ir_and_sql() {
    let path = write(
        &scratch(),
        "satisfying.pietto",
        &satisfying_source("missing"),
    );
    let result = run(&["emit-sql", s(&path), "--dialect", "postgres"]);
    assert_eq!(result.code, 1, "{result:?}");
    assert_eq!(result.out, "");
    assert!(
        result
            .err
            .contains("PIE-S2324 error: Unknown select output in having: missing"),
        "{result:?}"
    );
    assert_eq!(result.stages, SEMANTIC);
}

/// tests/test_ir_satisfying_ir.py::test_emit_sql_json_invalid_satisfying_still_fails_without_artifacts
#[test]
fn test_emit_sql_json_invalid_satisfying_still_fails_without_artifacts() {
    let path = write(
        &scratch(),
        "satisfying.pietto",
        &satisfying_source("missing"),
    );
    let result = run(&[
        "emit-sql",
        s(&path),
        "--dialect",
        "postgres",
        "--format=json",
    ]);
    assert_eq!(result.code, 1, "{result:?}");
    let document = result.json();
    assert_eq!(document["ok"], false);
    assert_eq!(document["artifacts"], json!([]));
    assert_eq!(result.codes(), ["PIE-S2324"]);
    assert_eq!(result.stages, SEMANTIC);
}
