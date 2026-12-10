//! `tests/test_semantic_decimal_precision_facts.py` (base `c32efdd`).

use pietto_ast::ast_nodes::Expr;
use pietto_ir::ir::model::{ExpressionIR, NullabilityIR};
use pietto_semantic::semantic::model::EffectiveNullability;

use super::{
    assert_no_precision_scale, compile, dumps, emit, public_documents, relation_ir, relation_key,
    select_expression,
};

const BASE_SOURCE: &str = "type Money = Decimal(12, 2)\nshape Order:\n    price: Decimal(12, 2)\n    \
                           tax: Decimal(10, 4)\n    amount: Int\n    score: Float\n    money: Money\n    \
                           status: Text\nsource orders: Order = postgres.table(\"orders\")\n";

const BASE_SHAPE: &str = "shape Order:\n    price: Decimal(12, 2)\n    tax: Decimal(10, 4)\n    amount: Int\n    score: Float\n";

/// The shared body of both public-surface tests: `names` are the three Decimal aggregates and
/// `known` the `count`, in `relation` of the script at `path`.
fn check_aggregates(source: &str, path: &str, connector: &str, relation: &str, known: &str) {
    let names = ["total", "average", "decimal_int_total"];
    let compiled = compile(source, path);
    let (ast, script, semantic, ir) = &compiled;
    let model = &semantic.model;
    let schema = &model.relation_row_schemas[&relation_key(ast, *script, relation)];
    for name in names {
        assert_eq!(schema.fields[name].resolved_type.name, "Decimal");
        assert_eq!(
            schema.fields[name].nullability,
            EffectiveNullability::Nullable
        );
    }
    assert_eq!(schema.fields[known].resolved_type.name, "Int");
    assert_eq!(
        schema.fields[known].nullability,
        EffectiveNullability::NonNull
    );

    for name in names.into_iter().chain([known]) {
        let aggregate = select_expression(ast, *script, relation, name);
        let Expr::CallExpr(call) = aggregate else {
            panic!("{name} is a call")
        };
        assert_eq!(
            model.decimal_expression_precision_scale_for(aggregate),
            None
        );
        if let Some(argument @ Expr::BinaryExpr(_)) = ast.get(call).arguments.first() {
            assert_eq!(
                model.decimal_expression_precision_scale_for(*argument),
                None
            );
        }
    }

    let relation_ir = relation_ir(ir, relation);
    let ir_field = |name: &str| {
        relation_ir
            .row_schema
            .fields
            .iter()
            .find(|f| f.name == name)
            .expect("a field")
            .clone()
    };
    for name in names {
        assert_eq!(ir_field(name).type_ref.canonical_name, "Decimal");
        assert_eq!(ir_field(name).type_ref.nullability, NullabilityIR::Nullable);
    }
    assert_eq!(ir_field(known).type_ref.canonical_name, "Int");
    assert_eq!(ir_field(known).type_ref.nullability, NullabilityIR::NonNull);
    for projection in &relation_ir.projections {
        if projection.name.as_deref() == Some("price") {
            continue;
        }
        assert!(
            matches!(projection.expression, ExpressionIR::AggregateCallIR(_)),
            "{:?}",
            projection.name
        );
    }

    let sql = emit(connector, ir);
    assert!(sql.diagnostics.is_empty(), "{:?}", sql.diagnostics);
    let text: Vec<&str> = sql.artifacts.iter().map(|a| a.sql.as_str()).collect();
    assert_no_precision_scale(&text.join("\n"));
    let dialect = if connector == "postgres.table" {
        "postgresql"
    } else {
        "mysql"
    };
    let (documents, _) = public_documents(path, dialect, &compiled, &sql, &semantic.diagnostics);
    for document in &documents {
        assert_no_precision_scale(&dumps(document));
    }
}

/// tests/test_semantic_decimal_precision_facts.py::test_aggregate_outputs_and_public_surfaces_remain_precision_scale_free
#[test]
fn test_aggregate_outputs_and_public_surfaces_remain_precision_scale_free() {
    for connector in ["postgres.table", "mysql.table"] {
        let source = BASE_SOURCE.replace("postgres.table", connector)
            + "table stats:\n    from orders\n    select:\n        total = sum(price)\n        \
               average = avg(price - tax)\n        decimal_int_total = sum(price + amount)\n        \
               known = count(price + tax)\n";
        check_aggregates(
            &source,
            "phase42_expr_fact.pietto",
            connector,
            "stats",
            "known",
        );
    }
}

/// tests/test_semantic_decimal_precision_facts.py::test_decimal_aggregate_results_and_public_outputs_remain_precision_scale_free
#[test]
fn test_decimal_aggregate_results_and_public_outputs_remain_precision_scale_free() {
    for connector in ["postgres.table", "mysql.table"] {
        let source = format!(
            "{BASE_SHAPE}source orders: Order = {connector}(\"orders\")\ntable decimal_stats:\n    from orders\n    \
             select:\n        total = sum(price)\n        average = avg(price - tax)\n        \
             decimal_int_total = sum(price + amount)\n        known_decimal_expr = count(price + tax)\n"
        );
        check_aggregates(
            &source,
            "phase42_decimal_fusion.pietto",
            connector,
            "decimal_stats",
            "known_decimal_expr",
        );
    }
}
